use crate::{call_control::Failure, config::Gateway as GatewayConfig};
use phone_core::home::RECORDINGS_ACCOUNT;
use reqwest::{
    Method, StatusCode,
    header::{ETAG, HeaderValue, IF_MATCH, SEC_WEBSOCKET_PROTOCOL},
};
use rusterisk_client::{
    CallEvents, CallId, CallSnapshot, ChooseDestination, Client, Error, MediaRequest,
};
use std::time::Duration;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig},
};
use uuid::Uuid;

const MAX_PHONE_MESSAGE_BYTES: usize = 524_288;
const PHONE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RECORDING_TIMEOUT: Duration = Duration::from_secs(120);

pub type PhoneSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The gateway that carries the calls of the home.
#[derive(Clone)]
pub struct CallGateway {
    calls: Client,
    http: reqwest::Client,
    url: url::Url,
    password: String,
}

impl CallGateway {
    pub fn new(config: &GatewayConfig, password: &str) -> anyhow::Result<Self> {
        Ok(Self {
            calls: Client::new(&config.url, &config.username, password)?,
            http: reqwest::Client::builder()
                .timeout(RECORDING_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            url: config.url.parse()?,
            password: password.into(),
        })
    }

    /// Opens the event stream, which starts with the live calls.
    pub async fn events(&self) -> Result<CallEvents, Error> {
        self.calls.events().await
    }

    /// Rings the phones of a destination for an offered call.
    pub async fn choose(&self, id: Uuid, destination: &str) -> Result<CallSnapshot, Failure> {
        let choice = ChooseDestination {
            destination: destination.into(),
        };
        let chosen = self.calls.choose_destination(&identity(id)?, &choice).await;
        chosen.map_err(|error| unavailable("choose", &error))
    }

    pub async fn media(&self, id: Uuid, request: &MediaRequest) -> Result<(), Failure> {
        let accepted = self.calls.call_media(&identity(id)?, request).await;
        accepted.map_err(|error| unavailable("media", &error))
    }

    /// Connects the browser phone, which signs in with its own SIP password.
    pub async fn connect_phone(&self) -> anyhow::Result<PhoneSocket> {
        let mut url = self.url.join("/ws")?;
        let scheme = match url.scheme() {
            "http" => "ws",
            "https" => "wss",
            _ => anyhow::bail!("invalid gateway scheme"),
        };
        url.set_scheme(scheme)
            .map_err(|()| anyhow::anyhow!("invalid gateway URL"))?;
        let mut request = url.as_str().into_client_request()?;
        let protocol = HeaderValue::from_static("sip");
        request
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, protocol);
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_PHONE_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_PHONE_MESSAGE_BYTES));
        let connecting = connect_async_with_config(request, Some(limits), false);
        let (socket, _) = tokio::time::timeout(PHONE_CONNECT_TIMEOUT, connecting).await??;
        Ok(socket)
    }

    /// Downloads a finished recording.
    pub async fn recording(&self, name: &str) -> Result<reqwest::Response, Failure> {
        let archive = self.archive(Method::GET, name)?.send().await;
        archive
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| refused("recording", &error))
    }

    /// Removes a recording from the gateway after the home stored it.
    pub async fn release_recording(&self, name: &str) -> Result<(), Failure> {
        let Some(stored) = present(self.archive(Method::HEAD, name)?).await? else {
            return Ok(());
        };
        let generation = stored.headers().get(ETAG).ok_or(Failure::Unavailable)?;
        let release = self.archive(Method::DELETE, name)?;
        present(release.header(IF_MATCH, generation))
            .await
            .map(drop)
    }

    fn archive(&self, method: Method, name: &str) -> Result<reqwest::RequestBuilder, Failure> {
        let mut url = self.url.clone();
        url.path_segments_mut()
            .map_err(|()| Failure::InvalidInput)?
            .pop_if_empty()
            .extend(["rusterisk", "recordings", name, "archive"]);
        let request = self.http.request(method, url);
        Ok(request.basic_auth(RECORDINGS_ACCOUNT, Some(&self.password)))
    }

    /// Ends a call, which can already have ended.
    pub async fn end(&self, id: Uuid) -> Result<(), Failure> {
        let ended = self.calls.end_call(&identity(id)?).await;
        ended.map_err(|error| unavailable("end", &error))
    }
}

fn identity(id: Uuid) -> Result<CallId, Failure> {
    CallId::try_from(id.to_string()).map_err(|_| Failure::InvalidInput)
}

fn unavailable(operation: &str, error: &Error) -> Failure {
    tracing::warn!(operation, code = "gateway_refused", %error);
    Failure::Unavailable
}

/// Asks for a recording that can already have left the gateway.
async fn present(request: reqwest::RequestBuilder) -> Result<Option<reqwest::Response>, Failure> {
    let response = request.send().await;
    let response = response.map_err(|error| refused("release", &error))?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status().map(Some);
    response.map_err(|error| refused("release", &error))
}

fn refused(operation: &str, error: &reqwest::Error) -> Failure {
    let status = error.status().map(|status| status.as_u16());
    tracing::warn!(operation, code = "gateway_refused", status);
    Failure::Unavailable
}
