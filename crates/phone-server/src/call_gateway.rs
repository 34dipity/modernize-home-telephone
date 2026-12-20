use crate::{config::Gateway as GatewayConfig, controller::Failure};
use rusterisk_client::{
    CallEvents, CallId, CallSnapshot, ChooseDestination, Client, Error, MediaRequest,
};
use uuid::Uuid;

/// The gateway that carries the calls of the home.
#[derive(Clone)]
pub struct CallGateway {
    calls: Client,
}

impl CallGateway {
    pub fn new(config: &GatewayConfig, password: &str) -> anyhow::Result<Self> {
        Ok(Self {
            calls: Client::new(&config.url, &config.username, password)?,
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
