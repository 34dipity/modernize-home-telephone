const REQUEST_CAPACITY: usize = 128;
const READY_WITHIN: Duration = Duration::from_secs(5);
const RECONNECT_AFTER: Duration = Duration::from_secs(2);
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(1);
const HOLD_SOUND: &str = "hold";
const MAX_TONES: usize = 32;

use crate::{
    call_gateway::CallGateway,
    config::{Config, valid_number},
    directory::caller_label,
    model::{Call, Command, Event, Phase, Recording, now},
    store::Store,
};
use phone_core::{
    Action, Route,
    home::{BROWSER, EVERY_PHONE, HANDSET},
    plugins::route_with_optional_reception,
};
use rusterisk_client::{
    CallEvent, CallSide, CallSnapshot, CallState, MediaRequest,
    api::{ChannelId, SoundId},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{Notify, broadcast, mpsc, oneshot, watch},
    time::Instant,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("external line is busy")]
    Busy,
    #[error("call does not exist")]
    NotFound,
    #[error("operation is not allowed in this call state")]
    InvalidTransition,
    #[error("invalid command input")]
    InvalidInput,
    #[error("telephone gateway is unavailable")]
    Unavailable,
    #[error("telephone operation failed")]
    Internal(#[from] anyhow::Error),
}

enum Request {
    Event {
        /// The number of event streams that ended before this one.
        stream: u64,
        event: CallEvent,
    },
    Lost,
    Command {
        id: Uuid,
        command: Command,
        reply: oneshot::Sender<Result<Call, Failure>>,
    },
    Serve {
        service: Service,
        reply: oneshot::Sender<Result<(), Failure>>,
    },
    Deletable {
        id: Uuid,
        reply: oneshot::Sender<Result<(), Failure>>,
    },
}

/// How the server treats a new call.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    /// The call enters the history.
    Open,
    /// The call rings without a history.
    Maintenance,
    /// The call ends, because the gateway stops soon.
    Closing,
}

/// The event streams and the service at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Readiness {
    /// The stream whose calls the server knows.
    known: Option<u64>,
    ended_streams: u64,
    open: bool,
}

impl Readiness {
    /// The list of a stream that already ended proves nothing.
    fn initialized(self) -> bool {
        self.known == Some(self.ended_streams)
    }

    fn ready(self) -> bool {
        self.open && self.initialized()
    }
}

#[derive(Clone)]
struct Announcer {
    readiness: watch::Sender<Readiness>,
    store: Store,
}

impl Announcer {
    /// Pauses or resumes the recording jobs before anybody sees the new readiness.
    fn change(&self, edit: impl FnOnce(&mut Readiness)) {
        self.readiness.send_modify(|readiness| {
            edit(readiness);
            self.store.pause_background(!readiness.ready());
        });
    }
}

struct Interface {
    sender: mpsc::Sender<Request>,
    readiness: watch::Receiver<Readiness>,
    stop: CancellationToken,
    stopped: CancellationToken,
}
impl Drop for Interface {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// What the server knows before it follows the calls.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    /// Another server still answers the calls.
    pub maintenance: bool,
    /// Each conversation needs a recording for its transcript.
    pub transcripts: bool,
}

/// The telephone line of the home.
#[derive(Clone)]
pub struct Control {
    pub store: Store,
    pub events: broadcast::Sender<Event>,
    inner: Arc<Interface>,
}

impl Control {
    pub fn start(config: Config, gateway: CallGateway, store: Store) -> Self {
        let start = Start {
            maintenance: false,
            transcripts: config.ai.transcribes(false),
        };
        Self::start_with(config, gateway, store, start)
    }

    pub fn start_with(config: Config, gateway: CallGateway, store: Store, start: Start) -> Self {
        store.pause_background(true);
        let (sender, receiver) = mpsc::channel(REQUEST_CAPACITY);
        let announcer = Announcer {
            readiness: watch::Sender::default(),
            store: store.clone(),
        };
        let stop = CancellationToken::new();
        let stopped = CancellationToken::new();
        let control = Self {
            events: store.events.clone(),
            store,
            inner: Arc::new(Interface {
                sender: sender.clone(),
                readiness: announcer.readiness.subscribe(),
                stop: stop.clone(),
                stopped: stopped.clone(),
            }),
        };
        let reconnect = Arc::new(Notify::new());
        let actor = Actor {
            config,
            gateway: gateway.clone(),
            store: control.store.clone(),
            announcer: announcer.clone(),
            stream: 0,
            service: if start.maintenance {
                Service::Maintenance
            } else {
                Service::Open
            },
            transcripts: start.transcripts,
            active: None,
            line: None,
            live: HashSet::new(),
            rejected: HashMap::new(),
            reconnect: reconnect.clone(),
        };
        let running = actor.run(receiver, stop.clone());
        let following = follow(gateway, sender, announcer, reconnect, stop);
        tokio::spawn(async move {
            tokio::join!(running, following);
            stopped.cancel();
        });
        control
    }

    pub fn ready(&self) -> bool {
        self.inner.readiness.borrow().ready() && !self.inner.sender.is_closed()
    }

    pub async fn command(&self, id: Uuid, command: Command) -> Result<Call, Failure> {
        let (reply, result) = oneshot::channel();
        let request = Request::Command { id, command, reply };
        let sent = self.inner.sender.send(request).await;
        sent.map_err(|_| Failure::Unavailable)?;
        result.await.map_err(|_| Failure::Unavailable)?
    }

    /// Reports whether the server knows every call of the gateway.
    pub fn initialized(&self) -> bool {
        self.inner.readiness.borrow().initialized() && !self.inner.sender.is_closed()
    }

    pub async fn maintenance(&self, enabled: bool) -> Result<(), Failure> {
        let service = if enabled {
            Service::Maintenance
        } else {
            Service::Open
        };
        self.serve(service).await
    }

    /// Enters maintenance, and ends each new call until the maintenance ends.
    /// Fails while the gateway can have a call that the server misses.
    pub async fn refuse_calls(&self) -> Result<(), Failure> {
        self.serve(Service::Closing).await
    }

    async fn serve(&self, service: Service) -> Result<(), Failure> {
        let (reply, result) = oneshot::channel();
        let request = Request::Serve { service, reply };
        let sent = self.inner.sender.send(request).await;
        sent.map_err(|_| Failure::Unavailable)?;
        result.await.map_err(|_| Failure::Unavailable)?
    }

    /// Refuses the deletion of a call that the gateway has or can have.
    pub async fn deletable(&self, id: Uuid) -> Result<(), Failure> {
        let (reply, result) = oneshot::channel();
        let sent = self
            .inner
            .sender
            .send(Request::Deletable { id, reply })
            .await;
        sent.map_err(|_| Failure::Unavailable)?;
        result.await.map_err(|_| Failure::Unavailable)?
    }

    /// Stops following the calls, and leaves them to the gateway.
    pub async fn shutdown(&self) {
        self.inner.stop.cancel();
        self.inner.stopped.cancelled().await;
    }

    /// Reports each change of the readiness for new calls.
    pub fn readiness(&self) -> watch::Receiver<Readiness> {
        self.inner.readiness.clone()
    }

    pub async fn wait_ready(&self) -> anyhow::Result<()> {
        let mut readiness = self.readiness();
        tokio::time::timeout(READY_WITHIN, readiness.wait_for(|now| now.ready())).await??;
        Ok(())
    }
}

struct Active {
    call: Call,
    answer_by: Option<Instant>,
    record_until: Option<Instant>,
    close_again: Option<Instant>,
    unsaved: bool,
}

/// The call that holds the line, with or without a history.
struct Line {
    id: Uuid,
    ringing: Ringing,
}

/// The first ringing of a call without a history.
enum Ringing {
    Awaited,
    Until(Instant),
    Over,
}

impl Line {
    fn of(id: Uuid) -> Self {
        Self {
            id,
            ringing: Ringing::Awaited,
        }
    }
}

enum Due {
    Reject(Uuid),
    Unanswered(Uuid),
    Close,
    Answer,
    Recording,
}

impl Active {
    /// Keeps the call of an earlier run, whose limits count from its start.
    fn adopted(call: Call, config: &Config) -> Self {
        let started = Duration::from_secs(now().saturating_sub(call.started_at));
        let patience = Duration::from_secs(config.timers.ringing_seconds.into());
        let until = |limit: Duration| Instant::now() + limit.saturating_sub(started);
        Self {
            answer_by: (call.phase == Phase::Ringing).then(|| until(patience)),
            record_until: (call.recording == Recording::Pending)
                .then(|| until(config.recording_limit())),
            ..Self::offered(call)
        }
    }

    fn offered(call: Call) -> Self {
        Self {
            call,
            answer_by: None,
            record_until: None,
            close_again: None,
            unsaved: false,
        }
    }
}

struct Actor {
    config: Config,
    gateway: CallGateway,
    store: Store,
    announcer: Announcer,
    /// The event stream that the last event came from.
    stream: u64,
    service: Service,
    transcripts: bool,
    active: Option<Active>,
    line: Option<Line>,
    /// Every call of the gateway, with or without a history.
    live: HashSet<Uuid>,
    /// Each rejected call that the gateway kept, and when the server tries again.
    rejected: HashMap<Uuid, Instant>,
    /// Requests a new list of the calls.
    reconnect: Arc<Notify>,
}

impl Actor {
    async fn run(mut self, mut receiver: mpsc::Receiver<Request>, stop: CancellationToken) {
        loop {
            let request = tokio::select! {
                () = stop.cancelled() => break,
                due = expired(self.deadline()) => {
                    if let Err(error) = self.expire(due).await {
                        tracing::warn!(operation = "call_deadline", code = "expiry_failed", %error);
                    }
                    continue;
                }
                request = receiver.recv() => request,
            };
            match request {
                Some(Request::Event { stream, event }) => {
                    self.stream = stream;
                    if let Err(error) = self.event(event).await {
                        tracing::warn!(operation = "gateway_event", code = "event_failed", %error);
                        if self.announcer.readiness.borrow().known.is_none() {
                            self.reconnect.notify_one();
                        }
                    }
                }
                Some(Request::Lost) => {
                    if let Err(error) = self.lose_stream().await {
                        tracing::warn!(operation = "gateway_stream", code = "resume_failed", %error);
                    }
                }
                Some(Request::Command { id, command, reply }) => {
                    let _ = reply.send(self.command(id, command).await);
                }
                Some(Request::Serve { service, reply }) => {
                    let _ = reply.send(self.serve(service));
                }
                Some(Request::Deletable { id, reply }) => {
                    let _ = reply.send(self.deletable(id));
                }
                None => break,
            }
        }
    }

    fn serve(&mut self, service: Service) -> Result<(), Failure> {
        let busy = self.active.is_some() || !self.live.is_empty();
        if busy && service != Service::Open {
            return Err(Failure::Busy);
        }
        let readiness = *self.announcer.readiness.borrow();
        if service == Service::Closing && !readiness.initialized() {
            return Err(Failure::Unavailable);
        }
        self.service = service;
        self.open(readiness.known.is_some());
        Ok(())
    }

    fn deletable(&self, id: Uuid) -> Result<(), Failure> {
        let active = self.active.as_ref();
        if active.is_some_and(|active| active.call.id == id) || self.live.contains(&id) {
            Err(Failure::Busy)
        } else if self.announcer.readiness.borrow().initialized() {
            Ok(())
        } else {
            Err(Failure::Unavailable)
        }
    }

    async fn command(&mut self, id: Uuid, command: Command) -> Result<Call, Failure> {
        let active = self.active.as_ref().ok_or(Failure::NotFound)?;
        if active.call.id != id || active.call.phase == Phase::Ended {
            return Err(Failure::NotFound);
        }
        match command {
            Command::Hangup => self.end("local_hangup").await,
            Command::Hold => {
                self.allowed(Action::Hold)?;
                let side = self.outside()?;
                let sound = SoundId::try_from(HOLD_SOUND.to_owned()).ok();
                let hold = MediaRequest::Hold { side, sound };
                self.gateway.media(id, &hold).await?;
                self.transition(Action::Hold, "state").await
            }
            Command::Resume => {
                self.allowed(Action::Resume)?;
                let resume = MediaRequest::Resume {
                    side: self.outside()?,
                };
                self.gateway.media(id, &resume).await?;
                self.transition(Action::Resume, "state").await
            }
            Command::Dtmf { digits } => {
                self.allowed(Action::Dtmf)?;
                if !valid_tones(&digits) {
                    return Err(Failure::InvalidInput);
                }
                let side = self.outside()?;
                let tones = MediaRequest::SendDigits { side, digits };
                let call = active.call.clone();
                self.gateway.media(id, &tones).await?;
                Ok(call)
            }
        }
    }

    /// The phase that an action leads to.
    fn allowed(&self, action: Action) -> Result<Phase, Failure> {
        let active = self.active.as_ref().ok_or(Failure::NotFound)?;
        let phase = phone_core::Phase::from(active.call.phase).apply(action);
        phase
            .map(Phase::from)
            .map_err(|_| Failure::InvalidTransition)
    }

    /// The side of the call that the telephone line carries.
    fn outside(&self) -> Result<CallSide, Failure> {
        let active = self.active.as_ref().ok_or(Failure::NotFound)?;
        Ok(if active.call.direction == "outbound" {
            CallSide::Destination
        } else {
            CallSide::Source
        })
    }

    /// The earliest moment at which the call needs attention.
    fn deadline(&self) -> Option<(Instant, Due)> {
        let active = self.active.iter().flat_map(|active| {
            let close = active.close_again.map(|at| (at, Due::Close));
            let answer = active.answer_by.map(|at| (at, Due::Answer));
            let recording = active.record_until.map(|at| (at, Due::Recording));
            [close, answer, recording].into_iter().flatten()
        });
        let rejected = self.rejected.iter().map(|(id, at)| (*at, Due::Reject(*id)));
        let line = self.line.iter().filter_map(|line| {
            let Ringing::Until(answer) = line.ringing else {
                return None;
            };
            Some((answer, Due::Unanswered(line.id)))
        });
        active.chain(rejected).chain(line).min_by_key(|(at, _)| *at)
    }

    async fn expire(&mut self, due: Due) -> Result<(), Failure> {
        match due {
            Due::Reject(id) => self.reject(id).await,
            Due::Unanswered(id) => {
                let ringing = Ringing::Over;
                self.line = Some(Line { id, ringing });
                self.reject(id).await
            }
            Due::Close => self.close().await,
            Due::Answer => self.end("no_answer").await.map(drop),
            Due::Recording => self.stop_recording().await,
        }
    }

    async fn stop_recording(&mut self) -> Result<(), Failure> {
        let active = self.active.as_mut().ok_or(Failure::NotFound)?;
        active.record_until = Some(Instant::now() + TRY_AGAIN_AFTER);
        let id = active.call.id;
        let name = recording_name(id)?;
        let request = MediaRequest::StopRecording { name };
        self.gateway.media(id, &request).await?;
        if let Some(active) = &mut self.active {
            active.record_until = None;
        }
        Ok(())
    }

    /// Accepts calls and recording jobs while the gateway is known and no maintenance runs.
    /// Whoever waits for the readiness then finds the jobs in the matching state.
    fn open(&self, known: bool) {
        self.announcer.change(|now| {
            now.known = known.then_some(self.stream);
            now.open = self.service == Service::Open;
        });
    }

    async fn lose_stream(&mut self) -> Result<(), Failure> {
        self.open(false);
        self.resume().await
    }

    /// Follows the gateway, which resumes a held person without an event stream.
    async fn resume(&mut self) -> Result<(), Failure> {
        if self.allowed(Action::Resume).is_ok() {
            self.transition(Action::Resume, "state").await?;
        }
        Ok(())
    }

    async fn event(&mut self, event: CallEvent) -> Result<(), Failure> {
        match event {
            CallEvent::Snapshot { calls } => self.reconcile(calls).await,
            CallEvent::Incoming { call } => {
                self.live.insert(parse(call.id.as_str())?);
                self.offer(call).await
            }
            CallEvent::Updated { call } => {
                if ended(&call) {
                    self.live.remove(&parse(call.id.as_str())?);
                }
                self.update(&call).await
            }
            CallEvent::RecordingFinished { id, stored, .. } => {
                let id = parse(id.as_str())?;
                if let Some(active) = self.active.as_mut().filter(|active| active.call.id == id) {
                    active.record_until = None;
                }
                if stored {
                    Ok(())
                } else {
                    self.lose_recording(id).await
                }
            }
            CallEvent::Digit { .. } => Ok(()),
        }
    }

    /// Compares the line with the calls that the gateway still has.
    /// The calls stay unknown until the server has read the history of each one.
    async fn reconcile(&mut self, calls: Vec<CallSnapshot>) -> Result<(), Failure> {
        let live = calls.iter().filter(|call| !ended(call));
        self.live = live
            .map(|call| parse(call.id.as_str()))
            .collect::<Result<_, _>>()?;
        if self.active.is_none() {
            self.adopt(&calls).await?;
        }
        let active = self.active.as_ref().map(|active| &active.call);
        if let Some(call) = active.filter(|call| call.phase != Phase::Ended) {
            match listed(&calls, call.id) {
                Some(listed) => self.update(listed).await?,
                None => self.end("gateway_disconnected").await.map(drop)?,
            }
        }
        if self.holds_line().is_none() {
            let mut held = calls.iter().filter(|call| !ended(call) && !waits(call));
            let held = held.find_map(|call| parse(call.id.as_str()).ok());
            self.line = held.map(Line::of);
        }
        for call in &calls {
            self.limit(parse(call.id.as_str())?, call.state);
        }
        let mut kept = Vec::new();
        for call in calls.into_iter().filter(|call| !ended(call)) {
            let saved = self.store.get(parse(call.id.as_str())?).await?;
            kept.push((call, saved.is_some_and(|saved| saved.phase == Phase::Ended)));
        }
        self.open(true);
        let mut offered = Ok(());
        for (call, over) in kept {
            offered = offered.and(self.take_up(call, over).await);
        }
        offered
    }

    /// Offers a waiting call, and repeats a hangup that the gateway refused before a restart.
    async fn take_up(&mut self, call: CallSnapshot, over: bool) -> Result<(), Failure> {
        if over {
            self.reject(parse(call.id.as_str())?).await
        } else if waits(&call) {
            self.offer(call).await
        } else {
            Ok(())
        }
    }

    /// Continues the call of an earlier run, or closes it when the gateway no longer has it.
    async fn adopt(&mut self, calls: &[CallSnapshot]) -> Result<(), Failure> {
        let unfinished = self.store.unfinished().await?;
        let Some(call) = unfinished.filter(|call| listed(calls, call.id).is_some()) else {
            self.store.recover(now()).await?;
            return Ok(());
        };
        self.occupy(Some(Active::adopted(call, &self.config)));
        let resumed = self.resume().await;
        if resumed.is_err() {
            self.active = None;
        }
        resumed
    }

    /// Marks a recording that the gateway never stored, during the call or after its end.
    async fn lose_recording(&mut self, id: Uuid) -> Result<(), Failure> {
        let lost = failed("recording_unavailable");
        if let Some(active) = self.active.as_mut().filter(|active| active.call.id == id) {
            active.call.recording = lost;
            let call = active.call.clone();
            return self.publish(&call, "recording").await;
        }
        let edit = |call: &mut Call| call.recording = lost;
        self.store
            .update_finished(id, "recording", now(), edit)
            .await?;
        Ok(())
    }

    fn holds_line(&self) -> Option<Uuid> {
        let line = self.line.as_ref().map(|line| line.id);
        line.filter(|line| self.live.contains(line))
    }

    async fn offer(&mut self, offered: CallSnapshot) -> Result<(), Failure> {
        let id = parse(offered.id.as_str())?;
        if self.service == Service::Closing {
            return self.reject(id).await;
        }
        let active = self.active.as_ref().map(|active| &active.call);
        let known = active.is_some_and(|call| call.id == id && call.phase != Phase::Ended);
        let finished = active.is_some_and(|call| call.id == id) && !known;
        if finished || self.holds_line().is_some_and(|line| line != id) {
            return self.reject(id).await;
        }
        self.line = Some(Line::of(id));
        let dialed = [HANDSET, BROWSER].contains(&offered.from.as_str());
        let (number, direction) = if dialed {
            (offered.number, "outbound")
        } else if valid_number(&offered.caller) {
            (offered.caller, "inbound")
        } else {
            ("anonymous".into(), "inbound")
        };
        let blocked = !dialed && self.blocks(&number).await?;
        if known {
            return self.route(blocked).await;
        }
        // An ended call can still wait for the history after it freed the line.
        if self.service == Service::Maintenance || self.active.is_some() {
            let destination = if dialed { &number } else { HANDSET };
            return if blocked {
                self.reject(id).await
            } else {
                self.gateway.choose(id, destination).await.map(drop)
            };
        }
        let label = if dialed {
            None
        } else {
            caller_label(&self.config.data_dir, &number).await
        };
        let call = Call {
            id,
            caller_label: label,
            ..Call::offered(number, direction.into(), now())
        };
        let saved = self.publish(&call, "incoming").await;
        if blocked && saved.is_err() {
            self.reject(id).await?;
        }
        saved?;
        self.occupy(Some(Active::offered(call)));
        self.route(blocked).await
    }

    async fn route(&mut self, blocked: bool) -> Result<(), Failure> {
        if blocked {
            self.end("number_blocked").await.map(drop)
        } else {
            self.choose().await
        }
    }

    async fn blocks(&self, number: &str) -> Result<bool, Failure> {
        let rules = self.store.settings().await?.rules;
        let rule = rules.get(number).copied().unwrap_or_default();
        Ok(route_with_optional_reception(rule.into(), false) == Route::End)
    }

    /// Rings every phone for an outside call, or the number that a phone dialed.
    /// The gateway rings its own fallback after a refused choice.
    async fn choose(&mut self) -> Result<(), Failure> {
        let call = &self.active.as_ref().ok_or(Failure::NotFound)?.call;
        let destination = if call.direction == "outbound" {
            call.caller.as_str()
        } else {
            EVERY_PHONE
        };
        if let Err(error) = self.gateway.choose(call.id, destination).await {
            tracing::warn!(operation = "call_choice", code = "fallback_rings", %error);
        }
        self.ring().await
    }

    /// Limits the first ringing of a call, even while the history refuses it.
    async fn ring(&mut self) -> Result<(), Failure> {
        if self.allowed(Action::Ring).is_err() {
            return Ok(());
        }
        let active = self.active.as_ref();
        let outbound = active.is_some_and(|active| active.call.direction == "outbound");
        let kind = if outbound { "dialing" } else { "ringing" };
        let saved = self.transition(Action::Ring, kind).await;
        let answer_by = self.answer_by();
        if let Some(active) = &mut self.active {
            active.answer_by = Some(answer_by);
        }
        saved.map(drop)
    }

    fn answer_by(&self) -> Instant {
        Instant::now() + Duration::from_secs(self.config.timers.ringing_seconds.into())
    }

    /// Limits the ringing of a call that holds the line without a history.
    fn limit(&mut self, id: Uuid, state: CallState) {
        let answer_by = self.answer_by();
        let active = self.active.as_ref().map(|active| active.call.id);
        let line = self.line.as_mut().filter(|line| line.id == id);
        let Some(line) = line.filter(|line| active != Some(line.id)) else {
            return;
        };
        match (state, &line.ringing) {
            (CallState::Calling | CallState::Ringing, Ringing::Awaited) => {
                line.ringing = Ringing::Until(answer_by);
            }
            (
                CallState::Answered
                | CallState::Connected
                | CallState::Ended
                | CallState::Interrupted,
                _,
            ) => line.ringing = Ringing::Over,
            (CallState::Calling | CallState::Ringing, Ringing::Until(_) | Ringing::Over)
            | (CallState::AwaitingDestination | CallState::Routing, _) => {}
        }
    }

    async fn update(&mut self, changed: &CallSnapshot) -> Result<(), Failure> {
        let id = parse(changed.id.as_str())?;
        if self
            .active
            .as_ref()
            .is_none_or(|active| active.call.id != id)
        {
            self.limit(id, changed.state);
            return Ok(());
        }
        if matches!(changed.state, CallState::Answered | CallState::Connected)
            && let Some(active) = &mut self.active
        {
            active.answer_by = None;
        }
        match changed.state {
            CallState::Connected if self.allowed(Action::Connect).is_ok() => self.connect().await,
            CallState::Ended | CallState::Interrupted => {
                self.end("remote_hangup").await?;
                Ok(())
            }
            CallState::Calling | CallState::Ringing => self.ring().await,
            CallState::AwaitingDestination
            | CallState::Routing
            | CallState::Answered
            | CallState::Connected => Ok(()),
        }
    }

    async fn connect(&mut self) -> Result<(), Failure> {
        let recording = self.record().await?;
        let limit = self.config.recording_limit();
        if let Some(active) = &mut self.active {
            active.record_until = match recording {
                Recording::Pending => Some(Instant::now() + limit),
                _ => None,
            };
            active.call.recording = recording;
        }
        self.transition(Action::Connect, "connected").await?;
        Ok(())
    }

    async fn record(&self) -> Result<Recording, Failure> {
        let settings = self.config.recording.as_ref();
        if !settings.map_or(self.transcripts, |recording| recording.enabled) {
            return Ok(Recording::None);
        }
        let room = crate::recordings::capacity(&self.config, &self.store).await;
        if !room.unwrap_or(false) {
            return Ok(failed("local_capacity"));
        }
        let id = self.active.as_ref().ok_or(Failure::NotFound)?.call.id;
        let name = recording_name(id)?;
        let request = MediaRequest::Record { name };
        let recorded = self.gateway.media(id, &request).await;
        Ok(recorded.map_or_else(|_| failed("recording_unavailable"), |()| Recording::Pending))
    }

    async fn hang_up(&mut self, id: Uuid) -> Result<(), Failure> {
        self.gateway.end(id).await?;
        self.live.remove(&id);
        Ok(())
    }

    /// Ends a call that never gets the line, and tries a refused end again later.
    async fn reject(&mut self, id: Uuid) -> Result<(), Failure> {
        self.rejected.remove(&id);
        if !self.live.contains(&id) {
            return Ok(());
        }
        let ended = self.hang_up(id).await;
        if ended.is_err() {
            self.rejected.insert(id, Instant::now() + TRY_AGAIN_AFTER);
        }
        ended
    }

    /// Ends the call in the history and in the gateway.
    async fn end(&mut self, reason: &str) -> Result<Call, Failure> {
        let phase = self.allowed(Action::End)?;
        let active = self.active.as_mut().ok_or(Failure::NotFound)?;
        active.call.phase = phase;
        active.call.ended_at = Some(now());
        active.call.reason = Some(reason.into());
        active.answer_by = None;
        active.record_until = None;
        active.unsaved = true;
        let ended = active.call.clone();
        self.close().await?;
        Ok(ended)
    }

    /// Frees the line even while the history refuses the end, and tries both again later.
    async fn close(&mut self) -> Result<(), Failure> {
        let active = self.active.as_ref().ok_or(Failure::NotFound)?;
        let call = active.call.clone();
        let saved = if active.unsaved {
            self.publish(&call, "ended").await
        } else {
            Ok(())
        };
        let freed = self.hang_up(call.id).await;
        if let Some(active) = &mut self.active {
            active.unsaved = saved.is_err();
            active.close_again = Some(Instant::now() + TRY_AGAIN_AFTER);
        }
        saved.and(freed)?;
        self.occupy(None);
        Ok(())
    }

    async fn transition(&mut self, action: Action, kind: &str) -> Result<Call, Failure> {
        let phase = self.allowed(action)?;
        let active = self.active.as_mut().ok_or(Failure::NotFound)?;
        active.call.phase = phase;
        active.answer_by = None;
        let call = active.call.clone();
        self.publish(&call, kind).await?;
        Ok(call)
    }

    /// Keeps the recording jobs away from the call on the line.
    fn occupy(&mut self, active: Option<Active>) {
        let owner = active.as_ref().map(|active| active.call.id);
        self.store.own_line(owner);
        if let Some(owner) = owner {
            self.line = Some(Line::of(owner));
        }
        self.active = active;
    }

    async fn publish(&self, call: &Call, kind: &str) -> Result<(), Failure> {
        let event = self.store.save(call, kind, now()).await?;
        tracing::info!(operation = "call_state", call_id = %call.id, phase = ?call.phase, event = kind, event_id = event.id);
        Ok(())
    }
}

fn ended(call: &CallSnapshot) -> bool {
    matches!(call.state, CallState::Ended | CallState::Interrupted)
}

/// The gateway still waits for the destination of the call.
fn waits(call: &CallSnapshot) -> bool {
    call.state == CallState::AwaitingDestination
}

fn listed(calls: &[CallSnapshot], id: Uuid) -> Option<&CallSnapshot> {
    let id = id.to_string();
    calls.iter().find(|call| call.id.as_str() == id)
}

fn parse(id: &str) -> Result<Uuid, Failure> {
    Uuid::parse_str(id).map_err(|_| Failure::InvalidInput)
}

fn failed(reason: &str) -> Recording {
    Recording::Failed {
        reason: reason.into(),
    }
}

fn recording_name(id: Uuid) -> Result<ChannelId, Failure> {
    ChannelId::try_from(format!("hp-{id}")).map_err(|_| Failure::InvalidInput)
}

fn valid_tones(digits: &str) -> bool {
    (1..=MAX_TONES).contains(&digits.len())
        && digits
            .bytes()
            .all(|digit| matches!(digit, b'0'..=b'9' | b'A'..=b'D' | b'*' | b'#'))
}

/// Waits for a deadline, or forever without one.
async fn expired(deadline: Option<(Instant, Due)>) -> Due {
    match deadline {
        Some((at, due)) => {
            tokio::time::sleep_until(at).await;
            due
        }
        None => std::future::pending().await,
    }
}

/// Passes each event of the gateway to the actor, and connects again after a lost stream.
async fn follow(
    gateway: CallGateway,
    sender: mpsc::Sender<Request>,
    announcer: Announcer,
    reconnect: Arc<Notify>,
    stop: CancellationToken,
) {
    for stream in 0.. {
        let connection = tokio::select! {
            () = stop.cancelled() => return,
            connection = gateway.events() => connection,
        };
        if let Ok(mut events) = connection {
            loop {
                let event = tokio::select! {
                    () = stop.cancelled() => return,
                    () = reconnect.notified() => break,
                    event = events.next() => event,
                };
                let Ok(Some(event)) = event else { break };
                if sender.send(Request::Event { stream, event }).await.is_err() {
                    return;
                }
            }
        }
        announcer.change(|now| now.ended_streams = stream + 1);
        if sender.send(Request::Lost).await.is_err() {
            return;
        }
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(RECONNECT_AFTER) => {}
        }
    }
}
