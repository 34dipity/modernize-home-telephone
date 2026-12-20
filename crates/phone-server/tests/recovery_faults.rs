#[path = "support/gateway.rs"]
mod gateway;

use axum::http::{Method, Request, StatusCode};
use gateway::{Gateway, PASSWORD};
use phone_server::{
    app::router,
    call_control::{Control, Start},
    call_gateway::CallGateway,
    config::Config,
    secrets::Secrets,
    store::Store,
};
use std::time::Duration;
use tower::ServiceExt;

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PATIENCE: Duration = Duration::from_secs(5);

struct Candidate {
    app: axum::Router,
    control: Control,
    _directory: tempfile::TempDir,
}

impl Candidate {
    async fn start(gateway: &Gateway) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let mut config = Config {
            data_dir: directory.path().into(),
            ..Config::default()
        };
        config.gateway.url = gateway.url.clone();
        let secrets = Secrets {
            gateway_password: PASSWORD.into(),
            sip_password: "test-password".into(),
            api_token: Some(TOKEN.into()),
            openai_key: None,
            webhook_secret: None,
            vapid_pem: None,
            ntfy_token: None,
            nas_credentials: None,
        };
        let database = directory.path().join("phone.sqlite");
        let store = Store::open(&database).await.unwrap();
        let client = CallGateway::new(&config.gateway, PASSWORD).unwrap();
        let control = Control::start_with(
            config.clone(),
            client.clone(),
            store,
            Start {
                maintenance: true,
                transcripts: false,
            },
        );
        Self {
            app: router(config, control.clone(), client, secrets),
            control,
            _directory: directory,
        }
    }

    async fn health(&self) -> StatusCode {
        let peer = std::net::SocketAddr::from(([127, 0, 0, 1], 1234));
        let request = Request::builder()
            .uri("/api/admin/ready")
            .header("authorization", format!("Bearer {TOKEN}"))
            .extension(axum::extract::ConnectInfo(peer))
            .body(axum::body::Body::empty())
            .unwrap();
        self.app.clone().oneshot(request).await.unwrap().status()
    }
}

#[tokio::test]
async fn a_candidate_is_healthy_after_the_gateway_lists_its_calls() {
    let gateway = Gateway::start().await;
    let candidate = Candidate::start(&gateway).await;
    let healthy = async {
        while candidate.health().await != StatusCode::NO_CONTENT {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(PATIENCE, healthy).await.unwrap();
    assert!(
        !candidate.control.ready(),
        "a paused candidate must refuse new calls"
    );
    assert!(candidate.control.store.background_paused());
    candidate.control.shutdown().await;
}

#[tokio::test]
async fn a_candidate_without_the_event_stream_stays_unhealthy() {
    let gateway = Gateway::start().await;
    gateway.refuse(Method::GET, "events", StatusCode::SERVICE_UNAVAILABLE);
    let candidate = Candidate::start(&gateway).await;
    let asked = async {
        while gateway.requests().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, asked).await.unwrap();
    assert_eq!(candidate.health().await, StatusCode::SERVICE_UNAVAILABLE);
    assert!(candidate.control.store.background_paused());
    candidate.control.shutdown().await;
}
