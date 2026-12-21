#[path = "support/gateway.rs"]
mod gateway;

use gateway::{Gateway, PASSWORD};
use phone_server::{
    call_control::{Control, Start},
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

async fn parts(
    gateway: &Gateway,
    directory: &Path,
    edit: impl FnOnce(&mut Config),
) -> (Config, CallGateway, Store) {
    let mut config = Config {
        data_dir: directory.into(),
        ..Config::default()
    };
    config.ai.provider = "disabled".into();
    config.gateway.url = gateway.url.clone();
    edit(&mut config);
    let store = Store::open(&directory.join("phone.sqlite")).await.unwrap();
    let client = CallGateway::new(&config.gateway, PASSWORD).unwrap();
    (config, client, store)
}

async fn connect(gateway: &Gateway, directory: &Path, edit: impl FnOnce(&mut Config)) -> Control {
    let (config, client, store) = parts(gateway, directory, edit).await;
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

use phone_server::model::{Rule, Settings};

impl Home {
    /// Waits until the gateway or the store reaches the expected state.
    async fn until(&self, what: &str, reached: impl Fn(&Self) -> bool) {
        let reached = async {
            while !reached(self) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let reached = tokio::time::timeout(PATIENCE, reached).await;
        assert!(reached.is_ok(), "{what}");
    }
}

#[tokio::test]
async fn a_blocked_number_ends_without_ringing() {
    let mut home = Home::start().await;
    let settings = Settings {
        rules: [(NUMBER.into(), Rule::Block)].into(),
        ..Settings::default()
    };
    home.control.store.set_settings(&settings).await.unwrap();
    let id = home.offer(LINE, NUMBER);
    let ended = home.next("ended").await;
    assert_eq!(ended.reason.as_deref(), Some("number_blocked"));
    home.until("the blocked call stays in the gateway", |home| {
        !home.gateway.live(id)
    })
    .await;
    assert!(home.gateway.choices(id).is_empty());
}

#[tokio::test]
async fn a_blocked_number_ends_even_when_the_history_refuses_it() {
    let home = Home::start().await;
    let settings = Settings {
        rules: [(NUMBER.into(), Rule::Block)].into(),
        ..Settings::default()
    };
    home.control.store.set_settings(&settings).await.unwrap();
    refuse_new_rows(home.directory.path());
    let id = home.offer(LINE, NUMBER);
    assert!(ends(&home.gateway, id).await);
    assert!(home.gateway.choices(id).is_empty());
}

#[tokio::test]
async fn a_caller_without_a_number_stays_anonymous() {
    for caller in ["", "Restricted", "0312 345678"] {
        let mut home = Home::start().await;
        home.offer(LINE, caller);
        assert_eq!(home.next("incoming").await.caller, "anonymous", "{caller}");
    }
}

#[cfg(feature = "plugin-phonebook")]
const LISTED: &str = "さくら病院（病院・診療所）";

#[cfg(feature = "plugin-phonebook")]
fn install_directory(data: &Path) {
    let dialed = phone_core::DialNumber::parse(b"0775511234").unwrap();
    let number = phone_core::directory::NationalNumber::from_dial(dialed).unwrap();
    let entries = [(number, LISTED.into())];
    let [source, revision] = ["1", "2"].map(|digit| digit.repeat(64));
    phone_plugin_phonebook::install(data, &source, &revision, 1, &entries).unwrap();
}

#[cfg(feature = "plugin-phonebook")]
impl Home {
    async fn unlabeled(&mut self, directory: &str) {
        let started = std::time::Instant::now();
        let id = self.offer(LINE, "0775511234");
        assert_eq!(
            self.next("incoming").await.caller_label,
            None,
            "{directory}"
        );
        assert_eq!(self.next("ringing").await.id, id);
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(900),
            "{directory}: {elapsed:?}"
        );
        self.control
            .command(id, phone_server::model::Command::Hangup)
            .await
            .unwrap();
    }
}

#[cfg(feature = "plugin-phonebook")]
#[tokio::test]
async fn the_directory_names_an_outside_caller() {
    let mut home = Home::start().await;
    install_directory(home.directory.path());
    home.offer(LINE, "+81775511234");
    let offered = home.next("incoming").await;
    assert_eq!(offered.caller_label.as_deref(), Some(LISTED));
    assert_eq!(
        home.next("ringing").await.caller_label,
        offered.caller_label
    );
}

#[cfg(feature = "plugin-phonebook")]
#[tokio::test]
async fn a_directory_that_cannot_answer_never_delays_the_ringing() {
    let mut home = Home::start().await;
    let index = home
        .directory
        .path()
        .join(phone_plugin_phonebook::INDEX_FILE);
    std::fs::write(&index, b"not a database").unwrap();
    home.unlabeled("damaged").await;
    std::fs::remove_file(&index).unwrap();
    install_directory(home.directory.path());
    let writer = rusqlite::Connection::open(&index).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    home.unlabeled("locked").await;
}

const HANDSET: &str = "201";

#[tokio::test]
async fn a_phone_reaches_the_number_that_it_dialed() {
    let mut home = Home::start().await;
    let id = home.offer(HANDSET, NUMBER);
    let offered = home.next("incoming").await;
    assert_eq!(offered.direction, "outbound");
    assert_eq!(offered.caller, NUMBER);
    assert_eq!(offered.caller_label, None);
    assert_eq!(home.next("dialing").await.phase, Phase::Ringing);
    assert_eq!(home.gateway.choices(id), [NUMBER]);
}

#[tokio::test]
async fn the_call_connects_after_both_people_can_talk() {
    let mut home = Home::start().await;
    let id = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(id).await;
    home.gateway.update(id, "answered");
    home.gateway.update(id, "connected");
    home.gateway.update(id, "connected");
    assert_eq!(home.next("connected").await.phase, Phase::Connected);
    let events = home.control.store.events_after(0).await.unwrap();
    let kinds: Vec<_> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, ["incoming", "ringing", "connected"]);
}

impl Home {
    async fn connected(&mut self, from: &str) -> Uuid {
        let id = self.offer(from, NUMBER);
        self.gateway.wait_choice(id).await;
        self.gateway.update(id, "connected");
        assert_eq!(self.next("connected").await.id, id);
        id
    }

    async fn stored(&self, id: Uuid) -> Option<Call> {
        self.control.store.get(id).await.unwrap()
    }
}

#[tokio::test]
async fn a_person_who_leaves_ends_the_call() {
    // A repeated announcement of the conversation adds nothing to the history.
    for talking in [false, true] {
        let mut home = Home::start().await;
        let id = if talking {
            let id = home.connected(LINE).await;
            home.gateway.update(id, "connected");
            id
        } else {
            let id = home.offer(LINE, NUMBER);
            home.gateway.wait_choice(id).await;
            id
        };
        home.gateway.update(id, "ended");
        let ended = home.next("ended").await;
        assert_eq!(ended.reason.as_deref(), Some("remote_hangup"));
        assert!(ended.ended_at.is_some());
        assert_eq!(home.stored(id).await, Some(ended), "talking={talking}");
        let events = home.control.store.events_after(0).await.unwrap();
        assert_eq!(events.len(), if talking { 4 } else { 3 });
    }
}

#[tokio::test]
async fn an_unanswered_call_stops_ringing() {
    for from in [LINE, HANDSET] {
        let mut home = Home::with(|config| config.timers.ringing_seconds = 1).await;
        let id = home.offer(from, NUMBER);
        let ended = home.next("ended").await;
        assert_eq!(ended.reason.as_deref(), Some("no_answer"), "{from}");
        home.until("the phones keep ringing", |home| !home.gateway.live(id))
            .await;
    }
}

#[tokio::test]
async fn an_unsaved_ringing_still_has_its_limit() {
    let mut home = Home::with(|config| config.timers.ringing_seconds = 1).await;
    let database = home.directory.path().join("phone.sqlite");
    let other = rusqlite::Connection::open(database).unwrap();
    other
        .execute_batch("CREATE TRIGGER refuse BEFORE UPDATE ON calls WHEN NEW.phase='\"ringing\"' BEGIN SELECT RAISE(ABORT, 'refused'); END")
        .unwrap();
    let id = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(id).await;
    let ended = home.next("ended").await;
    assert_eq!(ended.reason.as_deref(), Some("no_answer"));
    home.until("the phones keep ringing", |home| !home.gateway.live(id))
        .await;
}

fn refuse_new_rows(directory: &Path) {
    let history = rusqlite::Connection::open(directory.join("phone.sqlite")).unwrap();
    history
        .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON calls BEGIN SELECT RAISE(ABORT, 'refused'); END")
        .unwrap();
}

async fn ends(gateway: &Gateway, id: Uuid) -> bool {
    let ended = async {
        while gateway.live(id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, ended).await.is_ok()
}

#[tokio::test]
async fn a_ringing_without_a_history_has_the_same_limit() {
    let home = Home::with(|config| config.timers.ringing_seconds = 1).await;
    refuse_new_rows(home.directory.path());
    for maintenance in [false, true] {
        home.control.maintenance(maintenance).await.unwrap();
        let id = home.offer(LINE, NUMBER);
        home.gateway.update(id, "ringing");
        assert!(ends(&home.gateway, id).await);
    }
}

#[tokio::test]
async fn a_restarted_server_limits_a_ringing_without_a_history() {
    let gateway = Gateway::start().await;
    let id = Uuid::new_v4();
    gateway.offer(id, LINE, NUMBER, "home");
    gateway.update(id, "ringing");
    let directory = tempfile::tempdir().unwrap();
    let limit = |config: &mut Config| config.timers.ringing_seconds = 1;
    let control = connect(&gateway, directory.path(), limit).await;
    control.wait_ready().await.unwrap();
    assert!(ends(&gateway, id).await);
}

#[tokio::test]
async fn an_answer_without_a_history_ends_the_ringing_limit() {
    let home = Home::with(|config| config.timers.ringing_seconds = 1).await;
    refuse_new_rows(home.directory.path());
    let id = home.offer(LINE, NUMBER);
    home.gateway.update(id, "ringing");
    home.gateway.update(id, "answered");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(home.gateway.live(id));
    home.gateway.update(id, "connected");
    home.gateway.update(id, "ringing");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(home.gateway.live(id));
}

#[tokio::test]
async fn an_answered_call_waits_for_its_audio_without_the_ringing_limit() {
    let mut home = Home::with(|config| config.timers.ringing_seconds = 1).await;
    let id = home.offer(LINE, NUMBER);
    home.next("ringing").await;
    home.gateway.update(id, "answered");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(home.gateway.live(id), "the answered call ended");
    home.gateway.update(id, "connected");
    assert_eq!(home.next("connected").await.id, id);
}

use phone_server::model::Command;

#[tokio::test]
async fn a_hangup_from_the_console_ends_the_call_everywhere() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    let ended = home.control.command(id, Command::Hangup).await.unwrap();
    assert_eq!(ended.phase, Phase::Ended);
    assert_eq!(ended.reason.as_deref(), Some("local_hangup"));
    assert!(!home.gateway.live(id));
    assert_eq!(home.stored(id).await, Some(ended));
}

#[tokio::test]
async fn a_second_call_ends_while_the_line_is_busy() {
    let mut home = Home::start().await;
    let first = home.connected(LINE).await;
    let second = home.offer(HANDSET, NUMBER);
    home.until("the second call stays", |home| !home.gateway.live(second))
        .await;
    assert!(home.gateway.choices(second).is_empty());
    assert_eq!(home.stored(second).await, None);
    assert!(home.gateway.live(first));
    home.control.command(first, Command::Hangup).await.unwrap();
    let third = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, third);
}

use serde_json::json;

#[tokio::test]
async fn a_hold_plays_music_to_the_outside_person() {
    for (from, side) in [(LINE, "source"), (HANDSET, "destination")] {
        let mut home = Home::start().await;
        let id = home.connected(from).await;
        let held = home.control.command(id, Command::Hold).await.unwrap();
        assert_eq!(held.phase, Phase::Held);
        let resumed = home.control.command(id, Command::Resume).await.unwrap();
        assert_eq!(resumed.phase, Phase::Connected);
        assert_eq!(
            home.gateway.media(id),
            [
                json!({"operation": "hold", "side": side, "sound": "hold"}),
                json!({"operation": "resume", "side": side}),
            ]
        );
    }
}

use axum::http::{Method, StatusCode};
use phone_server::call_control::Failure;

#[tokio::test]
async fn a_refused_hold_leaves_the_conversation_connected() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway
        .refuse(Method::POST, "media", StatusCode::SERVICE_UNAVAILABLE);
    let refused = home.control.command(id, Command::Hold).await;
    assert!(matches!(refused, Err(Failure::Unavailable)), "{refused:?}");
    assert_eq!(home.stored(id).await.unwrap().phase, Phase::Connected);
}

#[tokio::test]
async fn keypad_tones_reach_the_outside_person() {
    for (from, side) in [(LINE, "source"), (HANDSET, "destination")] {
        let mut home = Home::start().await;
        let id = home.connected(from).await;
        let tones = |digits: &str| Command::Dtmf {
            digits: digits.into(),
        };
        home.control.command(id, tones("12*#A")).await.unwrap();
        for digits in ["", "12x", &"1".repeat(33)] {
            let refused = home.control.command(id, tones(digits)).await;
            assert!(matches!(refused, Err(Failure::InvalidInput)), "{digits}");
        }
        assert_eq!(
            home.gateway.media(id),
            [json!({"operation": "send_digits", "side": side, "digits": "12*#A"})]
        );
    }
}

#[tokio::test]
async fn commands_need_a_live_call_in_a_suitable_phase() {
    let mut home = Home::start().await;
    let id = home.offer(LINE, NUMBER);
    home.next("ringing").await;
    for command in [
        Command::Hold,
        Command::Resume,
        Command::Dtmf { digits: "1".into() },
    ] {
        let refused = home.control.command(id, command).await;
        assert!(
            matches!(refused, Err(Failure::InvalidTransition)),
            "{refused:?}"
        );
    }
    let unknown = home.control.command(Uuid::new_v4(), Command::Hangup).await;
    assert!(matches!(unknown, Err(Failure::NotFound)), "{unknown:?}");
    home.control.command(id, Command::Hangup).await.unwrap();
    let repeated = home.control.command(id, Command::Hangup).await;
    assert!(matches!(repeated, Err(Failure::NotFound)), "{repeated:?}");
    assert!(home.gateway.media(id).is_empty());
}

use phone_server::{config::CallRecording, model::Recording};

fn recorded(config: &mut Config, max_seconds: u32) {
    let spool = config.data_dir.join("spool");
    std::fs::create_dir_all(&spool).unwrap();
    config.recording = Some(CallRecording {
        enabled: true,
        max_seconds,
        gateway_spool_dir: spool,
        nas: None,
    });
}

#[tokio::test]
async fn a_conversation_is_recorded_after_both_people_can_talk() {
    let mut home = Home::with(|config| recorded(config, 60)).await;
    let id = home.offer(LINE, NUMBER);
    home.next("ringing").await;
    assert!(home.gateway.media(id).is_empty());
    home.gateway.update(id, "connected");
    assert_eq!(home.next("connected").await.recording, Recording::Pending);
    let record = json!({"operation": "record", "name": format!("hp-{id}")});
    assert_eq!(home.gateway.media(id), [record]);
}

#[cfg(feature = "plugin-ai")]
#[tokio::test]
async fn a_transcript_needs_a_recording_without_a_recording_section() {
    for (provider, key, expected) in [
        ("mock", false, Recording::Pending),
        ("openai", true, Recording::Pending),
        ("openai", false, Recording::None),
        ("disabled", true, Recording::None),
    ] {
        let gateway = Gateway::start().await;
        let directory = tempfile::tempdir().unwrap();
        let provide = |config: &mut Config| config.ai.provider = provider.into();
        let (config, client, store) = parts(&gateway, directory.path(), provide).await;
        let start = Start {
            maintenance: false,
            transcripts: config.ai.transcribes(key),
        };
        let control = Control::start_with(config, client, store, start);
        control.wait_ready().await.unwrap();
        let mut home = Home {
            events: control.events.subscribe(),
            gateway,
            control,
            directory,
        };
        home.offer(LINE, NUMBER);
        let id = home.next("ringing").await.id;
        home.gateway.update(id, "connected");
        let connected = home.next("connected").await;
        assert_eq!(connected.recording, expected, "{provider} {key}");
    }
}

#[tokio::test]
async fn a_full_store_leaves_the_conversation_without_a_recording() {
    let mut home = Home::with(|config| recorded(config, 60)).await;
    let filled = home.directory.path().join("spool/filled.wav");
    std::fs::File::create(filled)
        .unwrap()
        .set_len(1 << 20)
        .unwrap();
    let mut settings = home.control.store.settings().await.unwrap();
    settings.recording_limit_bytes = Some(1 << 20);
    home.control.store.set_settings(&settings).await.unwrap();
    let id = home.connected(LINE).await;
    let failed = Recording::Failed {
        reason: "local_capacity".into(),
    };
    assert_eq!(home.stored(id).await.unwrap().recording, failed);
    assert!(home.gateway.media(id).is_empty());
}

#[tokio::test]
async fn a_refused_recording_leaves_the_conversation_connected() {
    let mut home = Home::with(|config| recorded(config, 60)).await;
    home.gateway
        .refuse(Method::POST, "media", StatusCode::SERVICE_UNAVAILABLE);
    let id = home.connected(LINE).await;
    let failed = Recording::Failed {
        reason: "recording_unavailable".into(),
    };
    assert_eq!(home.stored(id).await.unwrap().recording, failed);
    assert!(home.gateway.live(id));
}

#[tokio::test]
async fn a_recording_stops_at_its_limit_while_the_people_keep_talking() {
    let mut home = Home::with(|config| recorded(config, 1)).await;
    let id = home.connected(LINE).await;
    let stop = json!({"operation": "stop_recording", "name": format!("hp-{id}")});
    home.until("the recording passes its limit", |home| {
        home.gateway.media(id).contains(&stop)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let stops = home.gateway.media(id);
    let stops = stops.iter().filter(|request| **request == stop);
    assert_eq!(stops.count(), 1);
    assert_eq!(home.stored(id).await.unwrap().phase, Phase::Connected);
}

#[tokio::test]
async fn a_refused_stop_of_the_recording_is_repeated() {
    let mut home = Home::with(|config| recorded(config, 1)).await;
    let id = home.connected(LINE).await;
    home.gateway
        .refuse(Method::POST, "media", StatusCode::SERVICE_UNAVAILABLE);
    let stop = json!({"operation": "stop_recording", "name": format!("hp-{id}")});
    for stops in [1, 2] {
        home.until("the recording continues", |home| {
            let media = home.gateway.media(id);
            media.iter().filter(|request| **request == stop).count() == stops
        })
        .await;
        home.gateway.accept();
    }
}

#[tokio::test]
async fn a_recording_that_already_finished_needs_no_stop() {
    let mut home = Home::with(|config| recorded(config, 1)).await;
    let id = home.connected(LINE).await;
    home.gateway.send(&json!({
        "event": "recording_finished", "id": id, "name": format!("hp-{id}"), "stored": true,
    }));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let record = json!({"operation": "record", "name": format!("hp-{id}")});
    assert_eq!(home.gateway.media(id), [record]);
    assert_eq!(home.stored(id).await.unwrap().recording, Recording::Pending);
}

#[tokio::test]
async fn a_recording_that_the_gateway_lost_counts_as_failed() {
    for ended in [false, true] {
        let mut home = Home::with(|config| recorded(config, 60)).await;
        let id = home.connected(LINE).await;
        if ended {
            home.gateway.update(id, "ended");
            home.next("ended").await;
        }
        home.gateway.send(&json!({
            "event": "recording_finished", "id": id, "name": format!("hp-{id}"), "stored": false,
        }));
        let failed = Recording::Failed {
            reason: "recording_unavailable".into(),
        };
        assert_eq!(home.next("recording").await.recording, failed, "{ended}");
    }
}

#[tokio::test]
async fn a_refused_hangup_is_repeated_until_the_line_is_free() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway
        .refuse(Method::DELETE, "call", StatusCode::SERVICE_UNAVAILABLE);
    let refused = home.control.command(id, Command::Hangup).await;
    assert!(matches!(refused, Err(Failure::Unavailable)), "{refused:?}");
    assert_eq!(home.stored(id).await.unwrap().phase, Phase::Ended);
    let deletable = home.control.deletable(id).await;
    assert!(matches!(deletable, Err(Failure::Busy)), "{deletable:?}");
    home.gateway.accept();
    home.until("the hangup is forgotten", |home| !home.gateway.live(id))
        .await;
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
    home.control.deletable(id).await.unwrap();
}

#[tokio::test]
async fn an_unsaved_end_never_silences_the_next_call() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    let database = home.directory.path().join("phone.sqlite");
    let other = rusqlite::Connection::open(database).unwrap();
    other
        .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'refused'); END")
        .unwrap();
    let refused = home.control.command(id, Command::Hangup).await;
    assert!(refused.is_err(), "{refused:?}");
    let next = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(next).await;
    assert_eq!(home.gateway.choices(next), [HANDSET]);
    assert!(home.gateway.live(next), "the caller lost the connection");
    other.execute_batch("DROP TRIGGER refuse").unwrap();
    assert_eq!(home.next("ended").await.id, id);
}

#[tokio::test]
async fn a_hangup_frees_the_line_while_the_history_is_locked() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    let database = home.directory.path().join("phone.sqlite");
    let other = rusqlite::Connection::open(database).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let refused = home.control.command(id, Command::Hangup).await;
    assert!(refused.is_err(), "{refused:?}");
    assert!(!home.gateway.live(id));
    other.execute_batch("ROLLBACK").unwrap();
    let ended = home.next("ended").await;
    assert_eq!(ended.reason.as_deref(), Some("local_hangup"));
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn a_conversation_survives_a_lost_event_stream() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.control.command(id, Command::Hold).await.unwrap();
    home.next("state").await;
    home.gateway.disconnect();
    // The gateway brings a held person back when the stream closes.
    assert_eq!(home.next("state").await.phase, Phase::Connected);
    home.control.wait_ready().await.unwrap();
    let ended = home.control.command(id, Command::Hangup).await.unwrap();
    assert_eq!(ended.reason.as_deref(), Some("local_hangup"));
}

#[tokio::test]
async fn a_call_that_ended_without_the_stream_ends_after_the_reconnection() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway.forget(id);
    home.gateway.disconnect();
    let ended = home.next("ended").await;
    assert_eq!(ended.reason.as_deref(), Some("gateway_disconnected"));
    home.control.wait_ready().await.unwrap();
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn a_failed_comparison_with_the_gateway_is_repeated() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    let database = home.directory.path().join("phone.sqlite");
    let other = rusqlite::Connection::open(database).unwrap();
    other
        .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'refused'); END")
        .unwrap();
    home.gateway.forget(id);
    home.gateway.disconnect();
    // The server asks the gateway to end the call after the history refused the end.
    home.until("the comparison never failed", |home| {
        let mut requests = home.gateway.requests().into_iter();
        requests.any(|request| request.method == Method::DELETE)
    })
    .await;
    assert!(!home.control.ready());
    other.execute_batch("DROP TRIGGER refuse").unwrap();
    home.control.wait_ready().await.unwrap();
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn a_lost_stream_never_hides_a_refused_hangup() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway
        .refuse(Method::DELETE, "call", StatusCode::SERVICE_UNAVAILABLE);
    let refused = home.control.command(id, Command::Hangup).await;
    assert!(refused.is_err(), "{refused:?}");
    home.gateway.forget(id);
    home.gateway.disconnect();
    home.until("the server stays ready", |home| !home.control.ready())
        .await;
    home.control.wait_ready().await.unwrap();
    home.gateway.accept();
    let freed = async {
        while home.control.deletable(id).await.is_err() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, freed).await.unwrap();
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn an_ended_stream_never_proves_that_the_server_knows_the_calls() {
    let home = Home::start().await;
    let answers = home.gateway.hold_choices();
    let id = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(id).await;
    assert!(home.control.initialized());
    // The server waits for the answer, so the lists of the next streams stay in its queue.
    for streams in 2..=3 {
        home.gateway.disconnect();
        home.until("the server opened no other stream", |home| {
            home.gateway.streams() == streams
        })
        .await;
        assert_eq!(home.knowledge(), UNAWARE, "stream {streams}");
    }
    answers.add_permits(1);
    home.until("the server never read the second list", |home| {
        home.gateway.choices(id).len() == 2
    })
    .await;
    assert_eq!(home.knowledge(), UNAWARE, "the second stream ended");
    answers.add_permits(1);
    home.until("the server never read the last list", |home| {
        home.knowledge() == AWARE
    })
    .await;
}

type Knowledge = [(&'static str, bool); 3];
const AWARE: Knowledge = [("initialized", true), ("ready", true), ("paused", false)];
const UNAWARE: Knowledge = [("initialized", false), ("ready", false), ("paused", true)];

impl Home {
    fn knowledge(&self) -> Knowledge {
        [
            ("initialized", self.control.initialized()),
            ("ready", self.control.ready()),
            ("paused", self.control.store.background_paused()),
        ]
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_releases_the_database_before_returning() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    for _ in 0..32 {
        let control = connect(&gateway, directory.path(), |_| {}).await;
        control.shutdown().await;
        drop(control);
        let database = directory.path().join("phone.sqlite");
        let opened = Store::open(&database).await.map(drop);
        assert_eq!(opened.err().map(|error| error.to_string()), None);
    }
}

#[tokio::test]
async fn a_call_that_waits_for_the_server_rings_after_the_connection() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    gateway.offer(id, LINE, NUMBER, "home");
    let control = connect(&gateway, directory.path(), |_| {}).await;
    gateway.wait_choice(id).await;
    assert_eq!(gateway.choices(id), ["200"]);
    control.shutdown().await;
}

/// Keeps a call that an earlier server saved, and that the gateway still offers.
async fn remembered(gateway: &Gateway, directory: &Path) -> Uuid {
    let store = Store::open(&directory.join("phone.sqlite")).await.unwrap();
    let call = Call::offered(NUMBER.into(), "inbound".into(), phone_server::model::now());
    store
        .save(&call, "incoming", call.started_at)
        .await
        .unwrap();
    gateway.offer(call.id, LINE, NUMBER, "home");
    call.id
}

async fn kinds(control: &Control) -> Vec<String> {
    let events = control.store.events_after(0).await.unwrap();
    events.into_iter().map(|event| event.kind).collect()
}

#[tokio::test]
async fn a_restarted_server_rings_the_call_that_it_only_saved() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let id = remembered(&gateway, directory.path()).await;
    let control = connect(&gateway, directory.path(), |_| {}).await;
    gateway.wait_choice(id).await;
    control.wait_ready().await.unwrap();
    control.shutdown().await;
    assert!(gateway.live(id), "the caller lost the connection");
    assert_eq!(gateway.choices(id), ["200"]);
    assert_eq!(kinds(&control).await, ["incoming", "ringing"]);
}

#[tokio::test]
async fn a_reconnected_server_keeps_the_caller_after_a_refused_choice() {
    let mut home = Home::start().await;
    home.gateway
        .refuse(Method::PUT, "destination", StatusCode::SERVICE_UNAVAILABLE);
    let id = home.offer(LINE, NUMBER);
    home.next("ringing").await;
    home.gateway.accept();
    home.gateway.disconnect();
    home.until("the server never chose again", |home| {
        home.gateway.choices(id).len() == 2 || !home.gateway.live(id)
    })
    .await;
    assert!(home.gateway.live(id), "the caller lost the connection");
    home.gateway.update(id, "connected");
    assert_eq!(home.next("connected").await.id, id);
    assert_eq!(
        kinds(&home.control).await,
        ["incoming", "ringing", "connected"]
    );
}

#[tokio::test]
async fn a_repeated_choice_never_restarts_the_ringing_limit() {
    let mut home = Home::with(|config| config.timers.ringing_seconds = 3).await;
    home.gateway
        .refuse(Method::PUT, "destination", StatusCode::SERVICE_UNAVAILABLE);
    let id = home.offer(LINE, NUMBER);
    home.next("ringing").await;
    let ringing = std::time::Instant::now();
    home.gateway.accept();
    home.gateway.disconnect();
    assert_eq!(
        home.next("ended").await.reason.as_deref(),
        Some("no_answer")
    );
    assert_eq!(home.gateway.choices(id).len(), 2);
    assert!(ringing.elapsed() < Duration::from_millis(4500));
}

#[tokio::test]
async fn a_restarted_server_limits_the_ringing_that_the_gateway_started() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let id = remembered(&gateway, directory.path()).await;
    gateway.update(id, "ringing");
    let limited = |config: &mut Config| config.timers.ringing_seconds = 1;
    let control = connect(&gateway, directory.path(), limited).await;
    let idle = async {
        while !gateway.idle() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let idle = tokio::time::timeout(PATIENCE, idle).await;
    assert!(idle.is_ok(), "the phones keep ringing");
    control.shutdown().await;
    assert_eq!(kinds(&control).await, ["incoming", "ringing", "ended"]);
}

#[tokio::test]
async fn a_restarted_server_ends_the_blocked_call_that_it_only_saved() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let id = remembered(&gateway, directory.path()).await;
    let database = directory.path().join("phone.sqlite");
    let settings = Settings {
        rules: [(NUMBER.into(), Rule::Block)].into(),
        ..Settings::default()
    };
    let store = Store::open(&database).await.unwrap();
    store.set_settings(&settings).await.unwrap();
    drop(store);
    let control = connect(&gateway, directory.path(), |_| {}).await;
    control.wait_ready().await.unwrap();
    control.shutdown().await;
    assert!(!gateway.live(id), "a blocked number rings");
    assert!(gateway.choices(id).is_empty());
    assert_eq!(kinds(&control).await, ["incoming", "ended"]);
}

impl Home {
    /// Starts the telephone server again on the same data.
    async fn restart(self, edit: impl FnOnce(&mut Config)) -> Self {
        self.control.shutdown().await;
        let Self {
            gateway,
            directory,
            control,
            ..
        } = self;
        drop(control);
        let control = connect(&gateway, directory.path(), edit).await;
        control.wait_ready().await.unwrap();
        Self {
            events: control.events.subscribe(),
            gateway,
            control,
            directory,
        }
    }
}

#[tokio::test]
async fn a_restarted_server_closes_a_call_that_the_gateway_no_longer_has() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway.forget(id);
    let home = home.restart(|_| {}).await;
    let ended = home.stored(id).await.unwrap();
    assert_eq!(ended.phase, Phase::Ended);
    assert_eq!(ended.reason.as_deref(), Some("service_restart"));
}

#[tokio::test]
async fn a_restarted_server_keeps_the_conversation() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    let before = home.stored(id).await;
    let home = home.restart(|_| {}).await;
    assert!(home.gateway.live(id));
    assert_eq!(home.stored(id).await, before);
    let ended = home.control.command(id, Command::Hangup).await.unwrap();
    assert_eq!(ended.reason.as_deref(), Some("local_hangup"));
    assert!(!home.gateway.live(id));
}

#[tokio::test]
async fn a_restarted_server_repeats_the_hangup_that_the_gateway_refused() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway
        .refuse(Method::DELETE, "call", StatusCode::SERVICE_UNAVAILABLE);
    let refused = home.control.command(id, Command::Hangup).await;
    assert!(refused.is_err(), "{refused:?}");
    let home = home.restart(|_| {}).await;
    let kept = home.control.deletable(id).await.is_err();
    home.gateway.accept();
    assert!(ends(&home.gateway, id).await);
    assert_eq!(
        (kept, home.control.deletable(id).await.is_ok()),
        (true, true)
    );
}

#[tokio::test]
async fn a_restarted_server_compares_the_calls_again_after_a_failed_lookup() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.gateway
        .refuse(Method::DELETE, "call", StatusCode::SERVICE_UNAVAILABLE);
    let refused = home.control.command(id, Command::Hangup).await;
    assert!(refused.is_err(), "{refused:?}");
    home.control.shutdown().await;
    let Home {
        gateway,
        directory,
        control,
        ..
    } = home;
    drop(control);
    gateway.accept();
    let other = rusqlite::Connection::open(directory.path().join("phone.sqlite")).unwrap();
    let saved = "SELECT payload FROM calls";
    let saved: String = other.query_row(saved, [], |row| row.get(0)).unwrap();
    other.execute("UPDATE calls SET payload='{}'", []).unwrap();
    let opened = gateway.streams();
    let control = connect(&gateway, directory.path(), |_| {}).await;
    let repeated = async {
        while gateway.streams() < opened + 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let repeated = tokio::time::timeout(PATIENCE, repeated).await.is_ok();
    other
        .execute("UPDATE calls SET payload=?1", [saved])
        .unwrap();
    assert_eq!((repeated, ends(&gateway, id).await), (true, true));
    control.wait_ready().await.unwrap();
}

#[tokio::test]
async fn a_restarted_server_keeps_every_row_until_it_knows_the_calls() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.control.command(id, Command::Hangup).await.unwrap();
    home.control.shutdown().await;
    let Home {
        gateway,
        directory,
        control,
        ..
    } = home;
    drop(control);
    gateway.refuse(Method::GET, "events", StatusCode::SERVICE_UNAVAILABLE);
    let control = connect(&gateway, directory.path(), |_| {}).await;
    let early = control.deletable(id).await;
    gateway.accept();
    control.wait_ready().await.unwrap();
    let kept = matches!(early, Err(Failure::Unavailable));
    assert_eq!((kept, control.deletable(id).await.is_ok()), (true, true));
    control.shutdown().await;
}

#[tokio::test]
async fn a_restarted_server_never_offers_an_ended_call_again() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let id = remembered(&gateway, directory.path()).await;
    let store = Store::open(&directory.path().join("phone.sqlite"))
        .await
        .unwrap();
    store.recover(phone_server::model::now()).await.unwrap();
    drop(store);
    let control = connect(&gateway, directory.path(), |_| {}).await;
    control.wait_ready().await.unwrap();
    control.shutdown().await;
    assert_eq!(kinds(&control).await, ["incoming", "interrupted"]);
    assert!(gateway.choices(id).is_empty());
    assert!(!gateway.live(id));
}

#[tokio::test]
async fn a_restarted_server_ends_the_hold_that_the_gateway_ended() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.control.command(id, Command::Hold).await.unwrap();
    let home = home.restart(|_| {}).await;
    assert_eq!(home.stored(id).await.unwrap().phase, Phase::Connected);
}

#[tokio::test]
async fn a_restarted_server_saves_the_ended_hold_after_a_refused_write() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.control.command(id, Command::Hold).await.unwrap();
    home.control.shutdown().await;
    let Home {
        gateway,
        directory,
        control,
        ..
    } = home;
    drop(control);
    let other = rusqlite::Connection::open(directory.path().join("phone.sqlite")).unwrap();
    other
        .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'refused'); END")
        .unwrap();
    let opened = gateway.streams();
    let control = connect(&gateway, directory.path(), |_| {}).await;
    let repeated = async {
        while gateway.streams() < opened + 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let repeated = tokio::time::timeout(PATIENCE, repeated).await.is_ok();
    let early = control.ready();
    other.execute_batch("DROP TRIGGER refuse").unwrap();
    control.wait_ready().await.unwrap();
    let saved = control.store.get(id).await.unwrap().unwrap().phase;
    control.shutdown().await;
    assert_eq!((repeated, early, saved), (true, false, Phase::Connected));
}

#[tokio::test]
async fn a_restarted_server_notices_the_answer_that_it_missed() {
    let mut home = Home::with(|config| recorded(config, 60)).await;
    let id = home.offer(LINE, NUMBER);
    home.next("ringing").await;
    home.control.shutdown().await;
    home.gateway.update(id, "connected");
    let home = home.restart(|config| recorded(config, 60)).await;
    let call = home.stored(id).await.unwrap();
    assert_eq!(call.phase, Phase::Connected);
    assert_eq!(call.recording, Recording::Pending);
}

#[tokio::test]
async fn a_restarted_server_limits_the_ringing_from_the_start_of_the_call() {
    let mut home = Home::with(|config| config.timers.ringing_seconds = 2).await;
    home.offer(LINE, NUMBER);
    home.next("ringing").await;
    home.control.shutdown().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let restarted = std::time::Instant::now();
    let mut home = home
        .restart(|config| config.timers.ringing_seconds = 2)
        .await;
    home.until("the phones ring again", |home| home.gateway.idle())
        .await;
    assert!(restarted.elapsed() < Duration::from_millis(1500));
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn a_restarted_server_limits_the_recording_from_the_start_of_the_call() {
    let mut home = Home::with(|config| recorded(config, 2)).await;
    let id = home.connected(LINE).await;
    home.control.shutdown().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let restarted = std::time::Instant::now();
    let home = home.restart(|config| recorded(config, 2)).await;
    let stop = json!({"operation": "stop_recording", "name": format!("hp-{id}")});
    home.until("the recording passes its limit", |home| {
        home.gateway.media(id).contains(&stop)
    })
    .await;
    assert!(restarted.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn recording_jobs_wait_for_the_gateway_and_for_the_end_of_the_call() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let unreachable = |config: &mut Config| config.gateway.url = "http://127.0.0.1:9/".into();
    let control = connect(&gateway, directory.path(), unreachable).await;
    assert!(control.store.background_paused());
    control.shutdown().await;
    drop(control);
    let mut home = Home::start().await;
    assert!(!home.control.store.background_paused());
    let id = home.connected(LINE).await;
    assert!(home.control.store.owns_line(id));
    home.control.command(id, Command::Hangup).await.unwrap();
    assert!(!home.control.store.owns_line(id));
    home.gateway.disconnect();
    home.until("the jobs continue without the gateway", |home| {
        home.control.store.background_paused()
    })
    .await;
    home.control.wait_ready().await.unwrap();
    assert!(!home.control.store.background_paused());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_ready_telephone_already_runs_its_recording_jobs() {
    const ROUNDS: usize = 500;
    let home = Home::start().await;
    for round in 0..ROUNDS {
        home.control.maintenance(true).await.unwrap();
        let observed = home.control.clone();
        let observer = tokio::task::spawn_blocking(move || {
            while !observed.ready() {
                std::hint::spin_loop();
            }
            observed.store.background_paused()
        });
        home.control.maintenance(false).await.unwrap();
        assert!(!observer.await.unwrap(), "round {round}");
    }
}

#[tokio::test]
async fn maintenance_lets_the_phones_ring_and_dial_without_a_history() {
    let mut home = Home::start().await;
    home.control.maintenance(true).await.unwrap();
    assert!(!home.control.ready());
    assert!(home.control.initialized());
    assert!(home.control.store.background_paused());
    let incoming = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(incoming).await;
    assert_eq!(home.gateway.choices(incoming), [HANDSET]);
    home.gateway.update(incoming, "ended");
    let outgoing = home.offer(HANDSET, NUMBER);
    home.gateway.wait_choice(outgoing).await;
    assert_eq!(home.gateway.choices(outgoing), [NUMBER]);
    home.gateway.update(outgoing, "ended");
    home.control.maintenance(false).await.unwrap();
    assert!(home.control.store.calls().await.unwrap().is_empty());
    assert!(home.control.ready());
    assert!(!home.control.store.background_paused());
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn maintenance_waits_for_the_end_of_the_call() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    let busy = home.control.maintenance(true).await;
    assert!(matches!(busy, Err(Failure::Busy)), "{busy:?}");
    home.control.command(id, Command::Hangup).await.unwrap();
    home.control.maintenance(true).await.unwrap();
}

impl Home {
    /// Waits until the server accepts maintenance.
    async fn quiet(&self) {
        let quiet = async {
            while self.control.maintenance(true).await.is_err() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(PATIENCE, quiet).await.unwrap();
    }
}

#[tokio::test]
async fn maintenance_waits_for_a_call_without_a_history() {
    let home = Home::start().await;
    home.control.maintenance(true).await.unwrap();
    let id = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(id).await;
    let busy = home.control.maintenance(true).await;
    assert!(matches!(busy, Err(Failure::Busy)), "{busy:?}");
    home.gateway.update(id, "ended");
    home.quiet().await;
}

#[tokio::test]
async fn maintenance_waits_for_a_call_that_started_without_the_server() {
    let home = Home::start().await;
    home.gateway.disconnect();
    home.until("the server stays ready", |home| !home.control.ready())
        .await;
    let id = home.offer(LINE, NUMBER);
    home.gateway.update(id, "ringing");
    home.control.wait_ready().await.unwrap();
    let busy = home.control.maintenance(true).await;
    assert!(matches!(busy, Err(Failure::Busy)), "{busy:?}");
    home.gateway.forget(id);
    home.gateway.disconnect();
    home.quiet().await;
}

#[tokio::test]
async fn nobody_starts_a_call_before_the_gateway_stops() {
    let mut home = Home::start().await;
    home.control.maintenance(true).await.unwrap();
    home.control.refuse_calls().await.unwrap();
    assert!(!home.control.ready());
    assert!(home.control.initialized());
    for from in [LINE, HANDSET] {
        let id = home.offer(from, NUMBER);
        home.until("a call stays in the gateway", |home| !home.gateway.live(id))
            .await;
        assert!(home.gateway.choices(id).is_empty(), "{from}");
    }
    assert!(home.control.store.calls().await.unwrap().is_empty());
    home.control.maintenance(false).await.unwrap();
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn the_gateway_never_stops_while_the_server_misses_its_calls() {
    let home = Home::start().await;
    home.gateway.disconnect();
    home.until("the server stays ready", |home| !home.control.ready())
        .await;
    home.gateway.update(home.offer(LINE, NUMBER), "connected");
    let unknown = home.control.refuse_calls().await;
    assert!(matches!(unknown, Err(Failure::Unavailable)), "{unknown:?}");
    home.control.wait_ready().await.unwrap();
    let busy = home.control.refuse_calls().await;
    assert!(matches!(busy, Err(Failure::Busy)), "{busy:?}");
}

#[tokio::test]
async fn the_gateway_never_stops_during_a_call_without_a_history() {
    let home = Home::start().await;
    home.control.maintenance(true).await.unwrap();
    let id = home.offer(LINE, NUMBER);
    home.gateway.wait_choice(id).await;
    let busy = home.control.refuse_calls().await;
    assert!(matches!(busy, Err(Failure::Busy)), "{busy:?}");
    home.gateway.update(id, "ended");
    let outgoing = home.offer(HANDSET, NUMBER);
    home.gateway.wait_choice(outgoing).await;
    assert_eq!(home.gateway.choices(outgoing), [NUMBER]);
}

#[tokio::test]
async fn a_blocked_number_stays_blocked_during_maintenance() {
    let home = Home::start().await;
    let settings = Settings {
        rules: [(NUMBER.into(), Rule::Block)].into(),
        ..Settings::default()
    };
    home.control.store.set_settings(&settings).await.unwrap();
    home.control.maintenance(true).await.unwrap();
    let id = home.offer(LINE, NUMBER);
    home.until("the blocked call stays in the gateway", |home| {
        !home.gateway.live(id)
    })
    .await;
    assert!(home.gateway.choices(id).is_empty());
}

#[tokio::test]
async fn a_candidate_server_starts_in_maintenance() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let (config, client, store) = parts(&gateway, directory.path(), |_| {}).await;
    let control = Control::start_with(
        config,
        client,
        store,
        Start {
            maintenance: true,
            transcripts: false,
        },
    );
    let reconciled = async {
        while !control.initialized() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, reconciled).await.unwrap();
    assert!(!control.ready());
    assert!(control.store.background_paused());
    control.maintenance(false).await.unwrap();
    assert!(control.ready());
    control.shutdown().await;
}

#[tokio::test]
async fn a_server_that_starts_in_maintenance_resumes_during_a_conversation() {
    let mut home = Home::start().await;
    let id = home.connected(LINE).await;
    home.control.shutdown().await;
    let start = Start {
        maintenance: true,
        transcripts: false,
    };
    let Home {
        gateway,
        directory,
        control,
        ..
    } = home;
    drop(control);
    let (config, client, store) = parts(&gateway, directory.path(), |_| {}).await;
    let control = Control::start_with(config, client, store, start);
    let reconciled = async {
        while !control.initialized() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, reconciled).await.unwrap();
    control.maintenance(false).await.unwrap();
    assert!(control.ready());
    let ended = control.command(id, Command::Hangup).await.unwrap();
    assert_eq!(ended.reason.as_deref(), Some("local_hangup"));
}

#[tokio::test]
async fn a_late_choice_follows_the_call_that_already_rings() {
    let mut home = Home::start().await;
    home.gateway
        .refuse(Method::PUT, "destination", StatusCode::CONFLICT);
    let id = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, id);
    assert!(home.gateway.live(id));
    home.gateway.update(id, "connected");
    assert_eq!(home.next("connected").await.id, id);
}

#[tokio::test]
async fn a_call_that_the_history_refuses_waits_for_the_fallback_of_the_gateway() {
    let mut home = Home::start().await;
    let refused = Uuid::new_v4();
    let database = home.directory.path().join("phone.sqlite");
    let other = rusqlite::Connection::open(database).unwrap();
    let refuse = format!(
        "CREATE TRIGGER refuse BEFORE INSERT ON calls WHEN NEW.id='{refused}' BEGIN SELECT RAISE(ABORT, 'refused'); END"
    );
    other.execute_batch(&refuse).unwrap();
    home.gateway.offer(refused, LINE, NUMBER, "home");
    let second = home.offer(HANDSET, NUMBER);
    home.until("the second call stays", |home| !home.gateway.live(second))
        .await;
    assert!(home.gateway.choices(second).is_empty());
    assert!(home.gateway.live(refused), "the caller lost the connection");
    assert!(home.gateway.choices(refused).is_empty());
    assert!(home.stored(refused).await.is_none());
    home.gateway.update(refused, "ended");
    let next = home.offer(LINE, NUMBER);
    assert_eq!(home.next("ringing").await.id, next);
}

#[tokio::test]
async fn a_second_call_ends_during_maintenance_as_well() {
    let home = Home::start().await;
    home.control.maintenance(true).await.unwrap();
    let first = home.offer(LINE, NUMBER);
    let second = home.offer(HANDSET, NUMBER);
    home.until("the second call stays", |home| !home.gateway.live(second))
        .await;
    assert!(home.gateway.choices(second).is_empty());
    assert_eq!(home.gateway.choices(first), [HANDSET]);
    assert!(home.gateway.live(first));
}

#[tokio::test]
async fn a_call_that_the_history_refuses_never_hides_the_next_waiting_call() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let (config, client, store) = parts(&gateway, directory.path(), |_| {}).await;
    let other = rusqlite::Connection::open(directory.path().join("phone.sqlite")).unwrap();
    other
        .execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON calls BEGIN SELECT RAISE(ABORT, 'refused'); END")
        .unwrap();
    let [first, second] = [1, 2].map(Uuid::from_u128);
    gateway.offer(first, LINE, NUMBER, "home");
    gateway.offer(second, HANDSET, "handset", NUMBER);
    let control = Control::start(config, client, store);
    control.wait_ready().await.unwrap();
    let ended = async {
        while gateway.live(second) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, ended).await.unwrap();
    assert!(gateway.live(first));
}

#[tokio::test]
async fn a_refused_rejection_is_repeated() {
    let mut home = Home::start().await;
    let first = home.connected(LINE).await;
    home.gateway
        .refuse(Method::DELETE, "call", StatusCode::SERVICE_UNAVAILABLE);
    let second = home.offer(HANDSET, NUMBER);
    home.until("the server never rejects the second call", |home| {
        let mut requests = home.gateway.requests().into_iter();
        requests.any(|request| request.method == Method::DELETE)
    })
    .await;
    home.gateway.accept();
    home.until("the second call stays", |home| !home.gateway.live(second))
        .await;
    assert!(home.gateway.live(first));
    assert_eq!(home.stored(second).await, None);
}

#[tokio::test]
async fn a_restarted_server_leaves_the_line_to_an_unknown_conversation() {
    let gateway = Gateway::start().await;
    let directory = tempfile::tempdir().unwrap();
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    gateway.offer(first, LINE, NUMBER, "home");
    gateway.update(first, "connected");
    gateway.offer(second, HANDSET, "handset", NUMBER);
    let control = connect(&gateway, directory.path(), |_| {}).await;
    control.wait_ready().await.unwrap();
    let ended = async {
        while gateway.live(second) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(PATIENCE, ended).await.unwrap();
    assert!(gateway.choices(second).is_empty());
    assert!(gateway.live(first));
}
