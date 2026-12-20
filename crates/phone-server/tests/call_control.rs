#[path = "support/gateway.rs"]
mod gateway;

use gateway::{Gateway, PASSWORD};
use phone_server::{
    call_control::Control, call_gateway::CallGateway, config::Config, store::Store,
};

struct Home {
    gateway: Gateway,
    control: Control,
    directory: tempfile::TempDir,
}

impl Home {
    async fn start() -> Self {
        let gateway = Gateway::start().await;
        let directory = tempfile::tempdir().unwrap();
        let control = connect(&gateway, directory.path()).await;
        Self {
            gateway,
            control,
            directory,
        }
    }
}

async fn connect(gateway: &Gateway, directory: &std::path::Path) -> Control {
    let mut config = Config {
        data_dir: directory.into(),
        ..Config::default()
    };
    config.gateway.url = gateway.url.clone();
    let store = Store::open(&directory.join("phone.sqlite")).await.unwrap();
    let client = CallGateway::new(&config.gateway, PASSWORD).unwrap();
    let control = Control::start(config, client, store);
    control.wait_ready().await.unwrap();
    control
}

#[tokio::test]
async fn the_telephone_is_ready_after_the_gateway_lists_its_calls() {
    let home = Home::start().await;
    assert!(home.control.ready());
    assert!(home.control.store.calls().await.unwrap().is_empty());
    assert!(home.directory.path().join("phone.sqlite").exists());
    assert_eq!(home.gateway.requests().len(), 1);
}
