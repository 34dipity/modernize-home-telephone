#[path = "support/gateway.rs"]
mod gateway;

use gateway::{Gateway, PASSWORD};
use phone_server::{
    call_control::Control,
    call_gateway::CallGateway,
    config::Config,
    model::{Call, Event, Phase},
    store::Store,
};
use std::{path::Path, time::Duration};
use uuid::Uuid;

const LINE: &str = "fxo";
const NUMBER: &str = "0312345678";
const PATIENCE: Duration = Duration::from_secs(5);

struct Home {
    gateway: Gateway,
    control: Control,
    events: tokio::sync::broadcast::Receiver<Event>,
    directory: tempfile::TempDir,
}

impl Home {
    async fn start() -> Self {
        Self::with(|_| {}).await
    }

    async fn with(edit: impl FnOnce(&mut Config)) -> Self {
        let gateway = Gateway::start().await;
        let directory = tempfile::tempdir().unwrap();
        let control = connect(&gateway, directory.path(), edit).await;
        control.wait_ready().await.unwrap();
        Self {
            events: control.events.subscribe(),
            gateway,
            control,
            directory,
        }
    }

    /// Waits for the next committed event of a kind.
    async fn next(&mut self, kind: &str) -> Call {
        let events = &mut self.events;
        let event = async {
            loop {
                let event = events.recv().await.unwrap();
                if event.kind == kind {
                    break event;
                }
            }
        };
        let event = tokio::time::timeout(PATIENCE, event).await;
        event
            .unwrap_or_else(|_| panic!("no {kind} event"))
            .call
            .unwrap()
    }

    fn offer(&self, from: &str, number: &str) -> Uuid {
        let id = Uuid::new_v4();
        if from == LINE {
            self.gateway.offer(id, from, number, "home");
        } else {
            self.gateway.offer(id, from, "handset", number);
        }
        id
    }
}

async fn connect(gateway: &Gateway, directory: &Path, edit: impl FnOnce(&mut Config)) -> Control {
    let mut config = Config {
        data_dir: directory.into(),
        ..Config::default()
    };
    config.ai.provider = "disabled".into();
    config.gateway.url = gateway.url.clone();
    edit(&mut config);
    let store = Store::open(&directory.join("phone.sqlite")).await.unwrap();
    let client = CallGateway::new(&config.gateway, PASSWORD).unwrap();
    Control::start(config, client, store)
}

#[tokio::test]
async fn the_telephone_is_ready_after_the_gateway_lists_its_calls() {
    let home = Home::start().await;
    assert!(home.control.ready());
    assert!(home.control.store.calls().await.unwrap().is_empty());
    assert!(home.directory.path().join("phone.sqlite").exists());
    assert_eq!(home.gateway.requests().len(), 1);
}

#[tokio::test]
async fn an_outside_call_enters_the_history_and_rings_every_phone() {
    let mut home = Home::start().await;
    let id = home.offer(LINE, NUMBER);
    let offered = home.next("incoming").await;
    assert_eq!(offered.id, id);
    assert_eq!(offered.direction, "inbound");
    assert_eq!(offered.caller, NUMBER);
    assert_eq!(offered.phase, Phase::Offered);
    assert_eq!(home.next("ringing").await.phase, Phase::Ringing);
    assert_eq!(home.gateway.choices(id), ["200"]);
}
