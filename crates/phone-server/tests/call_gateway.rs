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
