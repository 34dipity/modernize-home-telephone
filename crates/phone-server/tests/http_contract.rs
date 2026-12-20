use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use phone_server::{
    app::router,
    call_control::Control,
    call_gateway::CallGateway,
    config::{Config, Mode},
    secrets::Secrets,
    store::Store,
};
use tower::ServiceExt;

async fn app(production: bool) -> (axum::Router, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config {
        data_dir: dir.path().into(),
        ..Config::default()
    };
    config.gateway.url = "http://127.0.0.1:0/".into();
    if production {
        config.mode = Mode::Production;
        config.ai.provider = "openai".into();
        config.public_origin = "https://phone.example.ts.net".into();
    }
    let secrets = Secrets {
        gateway_password: "password".into(),
        sip_password: "sip-password".into(),
        api_token: Some("a".repeat(32)),
        openai_key: None,
        webhook_secret: None,
        vapid_pem: None,
        ntfy_token: None,
        nas_credentials: None,
    };
    let gateway = CallGateway::new(&config.gateway, &secrets.gateway_password).unwrap();
    let store = Store::open(&dir.path().join("phone.sqlite")).await.unwrap();
    let control = Control::start(config.clone(), gateway.clone(), store);
    (router(config, control, gateway, secrets), dir)
}

fn request(path: &str, user: Option<&str>, peer: &str) -> Request<Body> {
    let mut request = Request::builder().uri(path).body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(peer.parse::<std::net::SocketAddr>().unwrap()));
    if let Some(user) = user {
        request
            .headers_mut()
            .insert("tailscale-user-login", user.parse().unwrap());
    }
    request
}

#[tokio::test]
async fn status_distinguishes_provider_configuration_from_a_live_external_connection() {
    for (production, expected) in [(false, cfg!(feature = "plugin-ai")), (true, false)] {
        let (app, _root) = app(production).await;
        let response = app
            .oneshot(request(
                "/api/status",
                Some("owner@example.invalid"),
                "127.0.0.1:1234",
            ))
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), 65536)
            .await
            .unwrap();
        let status: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status["ai_configured"], expected);
        assert!(status.get("ai_ready").is_none());
    }
}

#[tokio::test]
async fn lab_serves_calls_and_health_without_cloud_credentials() {
    let (app, _dir) = app(false).await;
    for path in [
        "/healthz",
        "/api/status",
        "/api/calls",
        "/api/settings",
        "/api/openapi.json",
    ] {
        let response = app
            .clone()
            .oneshot(request(path, None, "127.0.0.1:1234"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn the_interface_names_the_refused_deletion_without_a_gateway() {
    let (app, _dir) = app(false).await;
    let call = format!("/api/calls/{}", uuid::Uuid::nil());
    let mut deletion = request(&call, None, "127.0.0.1:1234");
    *deletion.method_mut() = axum::http::Method::DELETE;
    let origin = Config::default().public_origin.parse().unwrap();
    deletion.headers_mut().insert("origin", origin);
    let refused = app.clone().oneshot(deletion).await.unwrap().status();
    let document = request("/api/openapi.json", None, "127.0.0.1:1234");
    let document = app.oneshot(document).await.unwrap().into_body();
    let document = axum::body::to_bytes(document, 1 << 20).await.unwrap();
    let document: serde_json::Value = serde_json::from_slice(&document).unwrap();
    let named = &document["paths"]["/api/calls/{id}"]["delete"]["responses"];
    let named = named.get(refused.as_str()).is_some();
    assert_eq!((refused, named), (StatusCode::SERVICE_UNAVAILABLE, true));
}

#[tokio::test]
async fn identity_headers_require_loopback_and_delegate_user_authorization_to_the_tailnet() {
    let (app, _dir) = app(true).await;
    for (user, peer, expected) in [
        (None, "127.0.0.1:1234", StatusCode::UNAUTHORIZED),
        (
            Some("other@example.invalid"),
            "127.0.0.1:1234",
            StatusCode::OK,
        ),
        (Some(""), "127.0.0.1:1234", StatusCode::UNAUTHORIZED),
        (Some("   "), "127.0.0.1:1234", StatusCode::UNAUTHORIZED),
        (
            Some("owner@example.invalid"),
            "192.0.2.1:1234",
            StatusCode::UNAUTHORIZED,
        ),
        (
            Some("owner@example.invalid"),
            "127.0.0.1:1234",
            StatusCode::OK,
        ),
    ] {
        let response = app
            .clone()
            .oneshot(request("/api/calls", user, peer))
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
    }
}

#[tokio::test]
async fn the_service_knows_no_command_that_the_gateway_decides() {
    const SPEAK: &str = r#"{"action":"speak","text":"読み上げ"}"#;
    const ANSWER: &str = r#"{"action":"answer"}"#;
    const TAKEOVER: &str = r#"{"action":"takeover"}"#;
    let (app, _dir) = app(false).await;
    for (command, expected) in [
        ("{\"action\":\"hangup\"}", StatusCode::NOT_FOUND),
        (SPEAK, StatusCode::UNPROCESSABLE_ENTITY),
        (ANSWER, StatusCode::UNPROCESSABLE_ENTITY),
        (TAKEOVER, StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let mut request = request(
            &format!("/api/calls/{}/commands", uuid::Uuid::nil()),
            None,
            "127.0.0.1:1234",
        );
        *request.method_mut() = axum::http::Method::POST;
        for (name, value) in [
            ("origin", "http://localhost:8787"),
            ("content-type", "application/json"),
        ] {
            request.headers_mut().insert(name, value.parse().unwrap());
        }
        *request.body_mut() = Body::from(command);
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            expected,
            "{command}"
        );
    }
}

#[tokio::test]
async fn mutating_requests_refuse_foreign_origins_even_with_a_valid_identity() {
    let (app, _dir) = app(true).await;
    let mut request = request(
        "/api/calls",
        Some("owner@example.invalid"),
        "127.0.0.1:1234",
    );
    *request.method_mut() = axum::http::Method::POST;
    request
        .headers_mut()
        .insert("origin", "https://attacker.example".parse().unwrap());
    request
        .headers_mut()
        .insert("content-type", "application/json".parse().unwrap());
    *request.body_mut() = Body::from("{\"number\":\"1\"}");
    assert_eq!(
        app.oneshot(request).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
}
