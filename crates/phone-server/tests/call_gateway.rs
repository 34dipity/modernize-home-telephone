use axum::{
    Router,
    http::{HeaderMap, Method, StatusCode, Uri},
    routing::any,
};
use phone_server::{call_gateway::CallGateway, config::Config};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const PASSWORD: &str = "gateway-password";
const RECORDINGS_ACCOUNT: &str = "Basic aG9tZXBob25lLXJlY29yZGluZ3M6Z2F0ZXdheS1wYXNzd29yZA==";

type Requests = Arc<Mutex<Vec<(Method, String, String)>>>;

async fn serve(router: Router) -> CallGateway {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = Config::default().gateway;
    config.url = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    CallGateway::new(&config, PASSWORD).unwrap()
}

/// A gateway that answers every request with one status and remembers the request.
async fn gateway(status: StatusCode) -> (CallGateway, Requests) {
    let requests = Requests::default();
    let seen = requests.clone();
    let answer = move |method: Method, uri: Uri, headers: HeaderMap| async move {
        let account = headers["authorization"].to_str().unwrap().to_owned();
        seen.lock()
            .unwrap()
            .push((method, uri.path().to_owned(), account));
        (status, "recorded audio")
    };
    let client = serve(Router::new().fallback(any(answer))).await;
    (client, requests)
}

#[tokio::test]
async fn a_recording_comes_from_the_archive_of_the_gateway() {
    let (client, requests) = gateway(StatusCode::OK).await;
    let id = Uuid::new_v4();
    let name = format!("hp-{id}");
    let recording = client.recording(&name).await.unwrap();
    assert_eq!(recording.text().await.unwrap(), "recorded audio");
    let path = format!("/rusterisk/recordings/{name}/archive");
    let expected = (Method::GET, path, RECORDINGS_ACCOUNT.to_owned());
    assert_eq!(*requests.lock().unwrap(), [expected]);
}

/// An archive that releases a recording only for the generation that it reports.
async fn release(stored: StatusCode, released: StatusCode) -> bool {
    let generation = "\"0123456789abcdef0123456789abcdef\"";
    let answer = move |method: Method, headers: HeaderMap| async move {
        let matches = headers.get("if-match").is_some_and(|tag| tag == generation);
        let status = match method {
            Method::HEAD => stored,
            Method::DELETE if matches => released,
            _ => StatusCode::PRECONDITION_REQUIRED,
        };
        (status, [("etag", generation)])
    };
    let client = serve(Router::new().fallback(any(answer))).await;
    client.release_recording("hp-1").await.is_ok()
}

#[tokio::test]
async fn the_gateway_releases_the_recording_that_it_reports() {
    use StatusCode as Status;
    assert!(release(Status::OK, Status::NO_CONTENT).await);
    for refusal in [Status::CONFLICT, Status::SERVICE_UNAVAILABLE] {
        assert!(!release(Status::OK, refusal).await, "{refusal}");
        assert!(!release(refusal, Status::NO_CONTENT).await, "{refusal}");
    }
}

#[tokio::test]
async fn a_recording_that_left_the_gateway_needs_no_release() {
    use StatusCode as Status;
    assert!(release(Status::NOT_FOUND, Status::CONFLICT).await);
    assert!(release(Status::OK, Status::NOT_FOUND).await);
}

#[tokio::test]
async fn the_browser_phone_speaks_sip_through_the_gateway_socket() {
    use axum::extract::ws::WebSocketUpgrade;
    use futures_util::{SinkExt, StreamExt};
    let echo = |upgrade: WebSocketUpgrade| async {
        upgrade
            .protocols(["sip"])
            .on_upgrade(|mut socket| async move {
                while let Some(Ok(message)) = socket.recv().await {
                    if socket.send(message).await.is_err() {
                        break;
                    }
                }
            })
    };
    let client = serve(Router::new().route("/ws", any(echo))).await;
    let mut socket = client.connect_phone().await.unwrap();
    socket.send("REGISTER sip:home".into()).await.unwrap();
    let answer = socket.next().await.unwrap().unwrap();
    assert_eq!(answer.into_text().unwrap(), "REGISTER sip:home");
}

#[tokio::test]
async fn the_phone_socket_refuses_a_message_beyond_its_limit() {
    use axum::extract::ws::{Message, WebSocketUpgrade};
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Error;
    const LIMIT: usize = 524_288;
    for size in [LIMIT, LIMIT + 1] {
        let flood = move |upgrade: WebSocketUpgrade| async move {
            let upgrade = upgrade.protocols(["sip"]);
            upgrade.on_upgrade(move |mut socket| async move {
                let _ = socket.send(Message::Binary(vec![0; size].into())).await;
            })
        };
        let client = serve(Router::new().route("/ws", any(flood))).await;
        let mut socket = client.connect_phone().await.unwrap();
        match socket.next().await.unwrap() {
            Ok(message) => assert_eq!(message.len(), LIMIT),
            Err(error) => assert!(size > LIMIT && matches!(error, Error::Capacity(_))),
        }
    }
}
