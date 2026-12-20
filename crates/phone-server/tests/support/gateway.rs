//! A gateway that keeps its calls in memory and speaks the call API to the telephone server.
#![allow(dead_code)]

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{any, get},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Semaphore, broadcast};

pub const PASSWORD: &str = "gateway-password";
const AUTHORIZATION: &str = "Basic aG9tZXBob25lOmdhdGV3YXktcGFzc3dvcmQ=";

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: Method,
    pub path: String,
    pub body: Value,
}

#[derive(Default)]
struct Calls {
    live: BTreeMap<String, Value>,
    requests: Vec<Request>,
    refusals: Vec<(Method, &'static str, StatusCode)>,
    held: Option<Arc<Semaphore>>,
}

#[derive(Clone)]
struct Shared {
    calls: Arc<Mutex<Calls>>,
    lines: broadcast::Sender<Option<String>>,
}

pub struct Gateway {
    pub url: String,
    shared: Shared,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Gateway {
    pub async fn start() -> Self {
        let shared = Shared {
            calls: Arc::default(),
            lines: broadcast::channel(64).0,
        };
        let router = Router::new()
            .route("/events", get(events))
            .route("/calls/{id}", any(call))
            .route("/calls/{id}/{operation}", any(operation))
            .with_state(shared.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            url,
            shared,
            server,
        }
    }

    /// Offers a call to the telephone server, which then chooses its destination.
    pub fn offer(&self, id: uuid::Uuid, from: &str, caller: &str, number: &str) {
        let call = json!({"id": id, "from": from, "caller": caller, "number": number, "state": "awaiting_destination"});
        let mut calls = self.shared.calls.lock().unwrap();
        calls.live.insert(id.to_string(), call.clone());
        self.shared
            .send(&json!({"event": "incoming", "call": call}));
    }

    /// Moves a live call to a state, and forgets it after its end.
    pub fn update(&self, id: uuid::Uuid, state: &str) {
        self.shared.update(&id.to_string(), state, None);
    }

    pub fn send(&self, event: &Value) {
        self.shared.send(event);
    }

    /// Closes every event stream, and leaves the calls running.
    pub fn disconnect(&self) {
        let _ = self.shared.lines.send(None);
    }

    /// Answers each matching request with an error until `accept` runs.
    pub fn refuse(&self, method: Method, operation: &'static str, status: StatusCode) {
        let mut calls = self.shared.calls.lock().unwrap();
        calls.refusals.push((method, operation, status));
    }

    pub fn accept(&self) {
        self.shared.calls.lock().unwrap().refusals.clear();
    }

    /// Delays the answer to each later choice until the returned permits allow it.
    pub fn hold_choices(&self) -> Arc<Semaphore> {
        let held = Arc::new(Semaphore::new(0));
        self.shared.calls.lock().unwrap().held = Some(held.clone());
        held
    }

    /// The number of event streams that the telephone server opened.
    pub fn streams(&self) -> usize {
        let opened = self.requests().into_iter();
        opened.filter(|request| request.path == "/events").count()
    }

    pub fn requests(&self) -> Vec<Request> {
        self.shared.calls.lock().unwrap().requests.clone()
    }

    /// The destinations that the telephone server chose for a call.
    pub fn choices(&self, id: uuid::Uuid) -> Vec<String> {
        let path = format!("/calls/{id}/destination");
        let chosen = self.requests().into_iter();
        chosen
            .filter(|request| request.method == Method::PUT && request.path == path)
            .map(|request| request.body["destination"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The audio operations that the telephone server requested for a call.
    pub fn media(&self, id: uuid::Uuid) -> Vec<Value> {
        let path = format!("/calls/{id}/media");
        let media = self.requests().into_iter();
        media
            .filter(|request| request.path == path)
            .map(|request| request.body)
            .collect()
    }

    pub async fn wait_choice(&self, id: uuid::Uuid) {
        let chosen = async {
            while self.choices(id).is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let chosen = tokio::time::timeout(Duration::from_secs(5), chosen).await;
        assert!(chosen.is_ok(), "no destination for {id}");
    }

    pub fn idle(&self) -> bool {
        self.shared.calls.lock().unwrap().live.is_empty()
    }

    /// Ends a call without an event, as a gateway does after its restart.
    pub fn forget(&self, id: uuid::Uuid) {
        let mut calls = self.shared.calls.lock().unwrap();
        calls.live.remove(&id.to_string());
    }

    /// Stops the gateway together with its event streams.
    pub fn stop(&self) {
        self.server.abort();
        self.disconnect();
    }

    pub fn live(&self, id: uuid::Uuid) -> bool {
        let calls = self.shared.calls.lock().unwrap();
        calls.live.contains_key(&id.to_string())
    }
}

impl Shared {
    fn send(&self, event: &Value) {
        let _ = self.lines.send(Some(format!("{event}\n")));
    }

    fn update(&self, id: &str, state: &str, destination: Option<&str>) -> Option<Value> {
        let mut calls = self.calls.lock().unwrap();
        let call = calls.live.get_mut(id)?;
        call["state"] = state.into();
        if let Some(destination) = destination {
            call["destination"] = destination.into();
        }
        let call = call.clone();
        if state == "ended" {
            calls.live.remove(id);
        }
        self.send(&json!({"event": "updated", "call": call}));
        Some(call)
    }

    fn admit(
        &self,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
        body: &Bytes,
        operation: &str,
    ) -> Result<Value, StatusCode> {
        if headers
            .get("authorization")
            .is_none_or(|value| value != AUTHORIZATION)
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let body = serde_json::from_slice(body).unwrap_or(Value::Null);
        let mut calls = self.calls.lock().unwrap();
        calls.requests.push(Request {
            method: method.clone(),
            path: uri.path().to_owned(),
            body: body.clone(),
        });
        match calls
            .refusals
            .iter()
            .find(|(refused, name, _)| refused == method && *name == operation)
        {
            Some((_, _, status)) => Err(*status),
            None => Ok(body),
        }
    }
}

fn refusal(status: StatusCode) -> Response {
    (status, Json(json!({"message": "refused"}))).into_response()
}

async fn events(State(shared): State<Shared>, headers: HeaderMap, uri: Uri) -> Response {
    if let Err(status) = shared.admit(&Method::GET, &uri, &headers, &Bytes::new(), "events") {
        return refusal(status);
    }
    let (mut lines, snapshot) = {
        let calls = shared.calls.lock().unwrap();
        let live: Vec<_> = calls.live.values().collect();
        (
            shared.lines.subscribe(),
            format!("{}\n", json!({"event": "snapshot", "calls": live})),
        )
    };
    let body = async_stream::stream! {
        yield Ok::<_, std::convert::Infallible>(snapshot);
        while let Ok(Some(line)) = lines.recv().await {
            yield Ok(line);
        }
    };
    Response::builder()
        .header("content-type", "application/x-ndjson")
        .body(Body::from_stream(body))
        .unwrap()
}

async fn call(
    State(shared): State<Shared>,
    Path(id): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(status) = shared.admit(&method, &uri, &headers, &body, "call") {
        return refusal(status);
    }
    if method == Method::DELETE {
        shared.update(&id, "ended", None);
        return StatusCode::NO_CONTENT.into_response();
    }
    let calls = shared.calls.lock().unwrap();
    match calls.live.get(&id) {
        Some(call) if method == Method::GET => Json(call.clone()).into_response(),
        _ => refusal(StatusCode::NOT_FOUND),
    }
}

async fn operation(
    State(shared): State<Shared>,
    Path((id, operation)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body = match shared.admit(&method, &uri, &headers, &body, &operation) {
        Ok(body) => body,
        Err(status) => return refusal(status),
    };
    match (method, operation.as_str()) {
        (Method::PUT, "destination") => {
            let held = shared.calls.lock().unwrap().held.clone();
            if let Some(held) = held {
                held.acquire().await.unwrap().forget();
            }
            match shared.update(&id, "ringing", body["destination"].as_str()) {
                Some(call) => Json(call).into_response(),
                None => refusal(StatusCode::NOT_FOUND),
            }
        }
        (Method::POST, "media") => StatusCode::ACCEPTED.into_response(),
        _ => refusal(StatusCode::NOT_FOUND),
    }
}
