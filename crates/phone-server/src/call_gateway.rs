use crate::config::Gateway as GatewayConfig;
use rusterisk_client::{CallEvents, Client, Error};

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
}
