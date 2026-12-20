const REQUEST_CAPACITY: usize = 128;
const READY_WITHIN: Duration = Duration::from_secs(5);
const RECONNECT_AFTER: Duration = Duration::from_secs(2);

use crate::{call_gateway::CallGateway, config::Config, store::Store};
use rusterisk_client::CallEvent;
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

enum Request {
    Event(CallEvent),
    Lost,
}

struct Interface {
    sender: mpsc::Sender<Request>,
    ready: watch::Receiver<bool>,
    stop: CancellationToken,
}
impl Drop for Interface {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// The telephone line of the home.
#[derive(Clone)]
pub struct Control {
    pub store: Store,
    inner: Arc<Interface>,
}

impl Control {
    pub fn start(_config: Config, gateway: CallGateway, store: Store) -> Self {
        let (sender, receiver) = mpsc::channel(REQUEST_CAPACITY);
        let (ready, readiness) = watch::channel(false);
        let stop = CancellationToken::new();
        let control = Self {
            store,
            inner: Arc::new(Interface {
                sender: sender.clone(),
                ready: readiness,
                stop: stop.clone(),
            }),
        };
        tokio::spawn(Actor { ready }.run(receiver, stop.clone()));
        tokio::spawn(follow(gateway, sender, stop));
        control
    }

    pub fn ready(&self) -> bool {
        *self.inner.ready.borrow() && !self.inner.sender.is_closed()
    }

    pub async fn wait_ready(&self) -> anyhow::Result<()> {
        let mut readiness = self.inner.ready.clone();
        tokio::time::timeout(READY_WITHIN, readiness.wait_for(|ready| *ready)).await??;
        Ok(())
    }
}

struct Actor {
    ready: watch::Sender<bool>,
}

impl Actor {
    async fn run(self, mut receiver: mpsc::Receiver<Request>, stop: CancellationToken) {
        loop {
            let request = tokio::select! {
                () = stop.cancelled() => break,
                request = receiver.recv() => request,
            };
            match request {
                Some(Request::Event(event)) => self.event(&event),
                Some(Request::Lost) => {
                    self.ready.send_replace(false);
                }
                None => break,
            }
        }
    }

    fn event(&self, event: &CallEvent) {
        if let CallEvent::Snapshot { .. } = event {
            self.ready.send_replace(true);
        }
    }
}

/// Passes each event of the gateway to the actor, and connects again after a lost stream.
async fn follow(gateway: CallGateway, sender: mpsc::Sender<Request>, stop: CancellationToken) {
    loop {
        let connection = tokio::select! {
            () = stop.cancelled() => return,
            connection = gateway.events() => connection,
        };
        if let Ok(mut events) = connection {
            loop {
                let event = tokio::select! {
                    () = stop.cancelled() => return,
                    event = events.next() => event,
                };
                let Ok(Some(event)) = event else { break };
                if sender.send(Request::Event(event)).await.is_err() {
                    return;
                }
            }
        }
        if sender.send(Request::Lost).await.is_err() {
            return;
        }
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(RECONNECT_AFTER) => {}
        }
    }
}
