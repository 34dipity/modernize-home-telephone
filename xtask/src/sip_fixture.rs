mod authentication;
mod caller;
mod line;
mod network;
pub use authentication::{
    HANDSET_RINGING, OUTSIDE, answering, check_connected, departure, run as authenticate_gateway,
    scenario,
};
pub use caller::LabCall;
pub use line::{LabLine, abandoned_call, lab_call};

const IMAGE_ID_LENGTH: usize = 71;
const IMAGE_ID_PREFIX_LENGTH: usize = 7;
const READINESS_ATTEMPTS: usize = 50;
const POLL_INTERVAL_MS: u64 = 100;
const COMPLETION: Duration = Duration::from_secs(6);
const CONTAINER_WORK_DIRECTORY: &str = "/tmp";
const LOOPBACK_ADDRESS: &str = "127.0.0.1";

use anyhow::{Context, ensure};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub fn check_report(report: &str) -> anyhow::Result<()> {
    check_counters(report, false)
}
pub fn check_client_report(report: &str) -> anyhow::Result<()> {
    check_counters(report, true)
}
fn check_counters(report: &str, outgoing: bool) -> anyhow::Result<()> {
    let mut lines = report.lines();
    let header: Vec<_> = lines
        .next()
        .context("missing SIPp counters")?
        .split(';')
        .collect();
    ensure!(
        header
            .iter()
            .filter(|name| !name.is_empty())
            .copied()
            .collect::<BTreeSet<_>>()
            .len()
            == header.iter().filter(|name| !name.is_empty()).count(),
        "duplicate SIPp counters"
    );
    let mut last = None;
    for line in lines {
        let fields: Vec<_> = line.split(';').collect();
        ensure!(fields.len() == header.len(), "truncated SIPp counters");
        last = Some(fields);
    }
    let last = last.context("missing SIPp observations")?;
    for (name, expected) in [
        ("IncomingCall(C)", u64::from(!outgoing)),
        ("OutgoingCall(C)", u64::from(outgoing)),
        ("SuccessfulCall(C)", 1),
        ("FailedCall(C)", 0),
        ("CurrentCall", 0),
    ] {
        let index = header
            .iter()
            .position(|field| *field == name)
            .context("missing SIPp counter")?;
        ensure!(
            last[index].trim().parse::<u64>()? == expected,
            "SIPp counter {name} differs from {expected}"
        );
    }
    Ok(())
}

/// A SIPp telephone on the loopback address of the lab, where each telephone needs its own ports.
struct Line {
    report: &'static str,
    signaling: &'static str,
    control: &'static str,
    media: &'static str,
}
const CARRIER_LINE: Line = Line {
    report: "sip",
    signaling: "5070",
    control: "5072",
    media: "6000",
};
const CARRIER_REGISTRATION: Line = Line {
    report: "sip-registration",
    ..CARRIER_LINE
};
const CARRIER_DEPARTURE: Line = Line {
    report: "sip-departure",
    ..CARRIER_LINE
};
const HANDSET_LINE: Line = Line {
    report: "handset",
    signaling: "5080",
    control: "5082",
    media: "6010",
};
const HANDSET_REGISTRATION: Line = Line {
    report: "handset-registration",
    ..HANDSET_LINE
};
const HANDSET_DEPARTURE: Line = Line {
    report: "handset-departure",
    ..HANDSET_LINE
};
const GATEWAY_ADDRESS: &str = "127.0.0.1:5060";

impl Line {
    /// Sends one request to the gateway, and requires its success.
    fn request(&self, directory: &Path, steps: &str) -> anyhow::Result<()> {
        let file = format!("{}.xml", self.report);
        crate::operations::private_file(&directory.join(&file), steps.as_bytes())?;
        let role = client_role(GATEWAY_ADDRESS, &format!("/artifacts/{file}"));
        self.run(
            directory,
            &["--rm"],
            &role.each_ref().map(String::as_str),
            "8s",
        )?;
        let report = directory.join(format!("{}.csv", self.report));
        check_client_report(&std::fs::read_to_string(report)?)
    }
    fn run(
        &self,
        directory: &Path,
        lifetime: &[&str],
        role: &[&str],
        limit: &str,
    ) -> anyhow::Result<()> {
        use std::os::unix::fs::MetadataExt as _;
        let identity = image()?;
        let metadata = std::fs::metadata(directory)?;
        let sandbox = [
            "--network",
            "host",
            "--read-only",
            "--tmpfs",
            "/tmp:rw,nosuid,nodev,size=16m",
            "--workdir",
            CONTAINER_WORK_DIRECTORY,
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--cpus",
            "1",
            "--memory",
            "128m",
            "--memory-swap",
            "128m",
            "--pids-limit",
            "64",
            "--user",
            &format!("{}:{}", metadata.uid(), metadata.gid()),
            "--mount",
            &format!(
                "type=bind,source={},target=/artifacts",
                std::fs::canonicalize(directory)?.display()
            ),
            &identity,
        ];
        let report = format!("/artifacts/{}.csv", self.report);
        let behavior = [
            "-i",
            LOOPBACK_ADDRESS,
            "-bind_local",
            "-p",
            self.signaling,
            "-ci",
            LOOPBACK_ADDRESS,
            "-cp",
            self.control,
            "-mi",
            LOOPBACK_ADDRESS,
            "-mp",
            self.media,
            "-rtp_echo",
            "-nostdin",
            "-m",
            "1",
            "-timeout",
            limit,
            "-timeout_error",
            "-trace_stat",
            "-fd",
            "1",
            "-stf",
            &report,
        ];
        crate::operations::run(
            "docker",
            &[&["run"], lifetime, &sandbox, role, &behavior].concat(),
        )
    }
}

/// The role of a telephone that sends the first request to the gateway.
/// SIPp alone repeats its dialog identity in each container, and the gateway refuses the repetition.
/// The identity also names each transaction, so it contains no `@`.
fn client_role(authority: &str, steps: &str) -> [String; 7] {
    let dialog = format!("{}-%u", uuid::Uuid::new_v4());
    [
        GATEWAY_ADDRESS,
        "-auth_uri",
        authority,
        "-cid_str",
        &dialog,
        "-sf",
        steps,
    ]
    .map(str::to_owned)
}

struct Telephone {
    name: String,
    line: &'static Line,
    check: fn(&str) -> anyhow::Result<()>,
}
impl Telephone {
    fn start(
        directory: &Path,
        line: &'static Line,
        role: &[&str],
        limit: &str,
        check: fn(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<Self> {
        crate::operations::private_directory(directory)?;
        let fixture = Self {
            name: format!("homephone-sip-{}", uuid::Uuid::new_v4()),
            line,
            check,
        };
        line.run(
            directory,
            &["--detach", "--name", &fixture.name],
            role,
            limit,
        )?;
        Ok(fixture)
    }
    /// Starts a telephone that waits for a call, and returns after it listens.
    fn answer(
        directory: &Path,
        line: &'static Line,
        role: &[&str],
        limit: &str,
    ) -> anyhow::Result<Self> {
        let fixture = Self::start(directory, line, role, limit, check_report)?;
        for _ in 0..READINESS_ATTEMPTS {
            let state = fixture.state()?;
            ensure!(state["Running"] == true, "SIPp exited before readiness");
            if directory
                .join(format!("{}.csv", line.report))
                .metadata()
                .is_ok_and(|metadata| metadata.len() > 0)
            {
                return Ok(fixture);
            }
            std::thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));
        }
        anyhow::bail!("SIPp did not publish its initial counters")
    }
    fn state(&self) -> anyhow::Result<serde_json::Value> {
        let output = Command::new("docker")
            .args(["inspect", "--format", "{{json .State}}", &self.name])
            .output()?;
        ensure!(output.status.success(), "SIPp container inspection failed");
        Ok(serde_json::from_slice(&output.stdout)?)
    }
    /// Waits for the end of the telephone, and reports its last state.
    fn stopped_within(&self, limit: Duration) -> anyhow::Result<Option<serde_json::Value>> {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            let state = self.state()?;
            if state["Running"] == false {
                return Ok(Some(state));
            }
            std::thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));
        }
        Ok(None)
    }
    fn finish(&self, directory: &Path, limit: Duration) -> anyhow::Result<()> {
        let completed = self.stopped_within(limit)?;
        let output = Command::new("docker").args(["logs", &self.name]).output()?;
        let mut bytes = output.stdout;
        bytes.extend_from_slice(&output.stderr);
        crate::operations::private_file(
            &directory.join(format!("{}.log", self.line.report)),
            &bytes,
        )?;
        let state = completed.context("SIPp did not complete its dialog")?;
        ensure!(
            state["ExitCode"] == 0 && state["OOMKilled"] == false,
            "SIPp failed or did not complete"
        );
        (self.check)(&std::fs::read_to_string(
            directory.join(format!("{}.csv", self.line.report)),
        )?)
    }
}
impl Drop for Telephone {
    fn drop(&mut self) {
        if let Err(error) = crate::operations::run("docker", &["rm", "--force", &self.name]) {
            eprintln!("SIPp fixture cleanup failed: {error:#}");
        }
    }
}

/// The last request of a telephone, which otherwise keeps ringing unattended for minutes.
struct Departure {
    directory: PathBuf,
    line: &'static Line,
    steps: String,
    requested: bool,
}
impl Departure {
    /// Requires the departure, which an abandoned fixture only attempts.
    fn complete(mut self) -> anyhow::Result<()> {
        self.request()
            .context("the telephone kept its registration")
    }
    fn request(&mut self) -> anyhow::Result<()> {
        self.requested = true;
        self.line.request(&self.directory, &self.steps)
    }
}
impl Drop for Departure {
    fn drop(&mut self) {
        if !self.requested
            && let Err(error) = self.request()
        {
            eprintln!("SIPp fixture kept its registration: {error:#}");
        }
    }
}

/// A telephone that the gateway can call until the fixture ends.
struct Registered {
    // The telephone frees its ports before the departure needs them.
    telephone: Telephone,
    departure: Departure,
}
impl Registered {
    fn new(
        directory: &Path,
        user: &str,
        password: &str,
        [registration, line, departure]: [&'static Line; 3],
        behavior: &str,
        limit: &str,
    ) -> anyhow::Result<Self> {
        crate::operations::private_directory(directory)?;
        let file = format!("{}.xml", line.report);
        crate::operations::private_file(&directory.join(&file), behavior.as_bytes())?;
        let arrival = scenario(user, true, true, true, password, Duration::ZERO);
        registration.request(directory, &arrival)?;
        let departure = Departure {
            directory: directory.to_owned(),
            line: departure,
            steps: self::departure(user, password),
            requested: false,
        };
        let role = ["-sf", &format!("/artifacts/{file}")];
        Ok(Self {
            telephone: Telephone::answer(directory, line, &role, limit)?,
            departure,
        })
    }
    fn finish(self, directory: &Path, limit: Duration) -> anyhow::Result<()> {
        self.telephone.finish(directory, limit)?;
        drop(self.telephone);
        self.departure.complete()
    }
}

/// Reads the password that the telephone line and the handset share.
pub fn gateway_password(installation: &Path) -> anyhow::Result<String> {
    std::fs::read_to_string(installation.join("config/secrets.env"))?
        .lines()
        .find_map(|line| line.strip_prefix("HOMEPHONE_GATEWAY_PASSWORD="))
        .map(str::to_owned)
        .context("missing gateway secret")
}

/// The telephone line of the lab, which answers one call from a phone of the home.
pub struct Carrier(Registered);
impl Carrier {
    pub fn start(directory: &Path, password: &str, number: &str) -> anyhow::Result<Self> {
        let behavior = answering("fxo", &format!("INVITE sip:{number}@"));
        let lines = [&CARRIER_REGISTRATION, &CARRIER_LINE, &CARRIER_DEPARTURE];
        Registered::new(directory, "fxo", password, lines, &behavior, "120s").map(Self)
    }
    /// Waits for the end of the call, and unregisters the telephone line.
    pub fn finish(self, directory: &Path) -> anyhow::Result<()> {
        self.0.finish(directory, COMPLETION)
    }
}

/// The lab handset, which receives one call and waits for the gateway to end it.
pub struct Handset(Registered);
impl Handset {
    /// Registers a handset that answers its call.
    pub fn answering(directory: &Path, password: &str) -> anyhow::Result<Self> {
        Self::register(
            directory,
            password,
            &answering("handset", "INVITE sip:handset@"),
        )
    }
    /// Registers a handset that rings until the caller leaves.
    pub fn ringing(directory: &Path, password: &str) -> anyhow::Result<Self> {
        Self::register(directory, password, HANDSET_RINGING)
    }
    fn register(directory: &Path, password: &str, behavior: &str) -> anyhow::Result<Self> {
        let lines = [&HANDSET_REGISTRATION, &HANDSET_LINE, &HANDSET_DEPARTURE];
        Registered::new(directory, "handset", password, lines, behavior, "60s").map(Self)
    }
    /// Waits for the end of the call, which a patient caller can delay, and unregisters the handset.
    pub fn finish(self, directory: &Path) -> anyhow::Result<()> {
        self.0.finish(directory, CALLER_SETUP)
    }
}

fn image() -> anyhow::Result<String> {
    use sha2::{Digest as _, Sha256};
    let inputs = [
        "verification/Dockerfile.sip",
        "deploy/apt-trust.conf",
        "deploy/debian.sources",
    ]
    .map(|path| crate::bundle::digest(Path::new(path)))
    .into_iter()
    .collect::<anyhow::Result<Vec<_>>>()?;
    let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(&inputs)?));
    let image = "homephone-verification-sip:local";
    let current = Command::new("docker")
        .args([
            "image",
            "inspect",
            "--format",
            "{{index .Config.Labels \"homephone.recipe\"}}",
            image,
        ])
        .output()?;
    if !current.status.success() || String::from_utf8_lossy(&current.stdout).trim() != hash {
        crate::operations::run(
            "docker",
            &[
                "build",
                "--platform",
                "linux/arm64",
                "--file",
                "verification/Dockerfile.sip",
                "--label",
                &format!("homephone.recipe={hash}"),
                "--tag",
                image,
                ".",
            ],
        )?;
    }
    let identity = Command::new("docker")
        .args(["image", "inspect", "--format", "{{.Id}}", image])
        .output()?;
    ensure!(identity.status.success(), "SIPp image is unavailable");
    let identity = String::from_utf8(identity.stdout)?.trim().to_owned();
    ensure!(
        identity.len() == IMAGE_ID_LENGTH
            && identity.starts_with("sha256:")
            && identity[IMAGE_ID_PREFIX_LENGTH..]
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit()),
        "SIPp requires an immutable image identity"
    );
    Ok(identity)
}

const CALLER_LINE: Line = Line {
    report: "caller",
    signaling: "5090",
    control: "5092",
    media: "6020",
};
// The media port echoes audio, and the caller plays its tone from the next ports.
const CALLER_TONE_PORTS: [&str; 4] = ["-min_rtp_port", "6030", "-max_rtp_port", "6039"];
pub const CALLER_SETUP: Duration = Duration::from_secs(15);

/// The telephone line of the lab, which carries one call at a time.
pub struct CallerLine {
    directory: PathBuf,
    password: String,
    calls: usize,
    current: Option<(Telephone, PathBuf)>,
}
impl CallerLine {
    pub fn new(directory: &Path, password: String) -> Self {
        Self {
            directory: directory.to_owned(),
            password,
            calls: 0,
            current: None,
        }
    }
    /// Starts a call after the previous caller left the line, and never cuts that caller off.
    pub fn dial(&mut self, call: &LabCall) -> anyhow::Result<()> {
        if let Some((telephone, _)) = &self.current {
            ensure!(
                telephone.stopped_within(COMPLETION)?.is_some(),
                "another caller is still on the line"
            );
        }
        self.finish()?;
        self.calls += 1;
        let directory = self.directory.join(format!("call-{}", self.calls));
        crate::operations::private_directory(&directory)?;
        crate::operations::private_file(
            &directory.join("caller.xml"),
            call.scenario(&self.password).as_bytes(),
        )?;
        crate::operations::private_file(
            &directory.join("caller.ulaw"),
            &crate::caller_tone().collect::<Vec<_>>(),
        )?;
        let role = client_role(&format!("home@{GATEWAY_ADDRESS}"), "/artifacts/caller.xml");
        let called = ["-s", "home"];
        let limit = format!("{}s", (call.longest() + CALLER_SETUP).as_secs());
        let telephone = Telephone::start(
            &directory,
            &CALLER_LINE,
            &[
                &role.each_ref().map(String::as_str)[..],
                &called,
                &CALLER_TONE_PORTS,
            ]
            .concat(),
            &limit,
            check_client_report,
        )?;
        self.current = Some((telephone, directory));
        Ok(())
    }
    /// Waits for the current caller to leave the line and checks the completed dialog.
    pub fn finish(&mut self) -> anyhow::Result<()> {
        self.finish_within(COMPLETION)
    }
    /// Waits for a caller who can still talk for the given time.
    pub fn finish_within(&mut self, limit: Duration) -> anyhow::Result<()> {
        match self.current.take() {
            Some((telephone, directory)) => telephone.finish(&directory, limit),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[test]
fn the_gateway_never_meets_the_same_dialog_again() {
    let dialog = || {
        let role = client_role(GATEWAY_ADDRESS, "/artifacts/registration.xml");
        let option = role.iter().position(|value| value == "-cid_str");
        option.map(|at| role[at + 1].clone())
    };
    let first = dialog().expect("SIPp repeats its own dialog identity");
    assert!(
        !first.contains('@'),
        "a transaction identity refuses {first}"
    );
    assert_ne!(Some(first), dialog());
}

#[cfg(test)]
#[test]
fn a_telephone_that_cannot_leave_fails_its_fixture() {
    let directory = tempfile::tempdir().unwrap();
    let departure = Departure {
        directory: directory.path().join("missing"),
        line: &HANDSET_DEPARTURE,
        steps: String::new(),
        requested: false,
    };
    assert!(departure.complete().is_err());
}

#[cfg(test)]
#[test]
fn a_telephone_that_leaves_takes_its_registration_along() {
    let arrival = scenario("handset", true, true, true, "secret", Duration::ZERO);
    let leaving = departure("handset", "secret");
    let requests = arrival.matches("REGISTER sip:").count();
    assert_eq!(leaving.matches("REGISTER sip:").count(), requests);
    assert_eq!(leaving.matches("\nExpires: 0\n").count(), requests);
    assert_eq!(
        leaving.matches("\nContact: <sip:handset@").count(),
        requests
    );
}

#[cfg(test)]
#[test]
fn every_transaction_of_a_telephone_belongs_to_its_dialog() {
    for register in [true, false] {
        let steps = scenario("handset", register, true, true, "secret", Duration::ZERO);
        let mut transactions: Vec<_> = steps
            .lines()
            .filter_map(|line| line.split_once(";branch="))
            .map(|(_, branch)| branch)
            .collect();
        assert!(!transactions.is_empty());
        let strays = transactions
            .iter()
            .filter(|branch| !branch.starts_with("z9hG4bK-[call_id]-"));
        assert_eq!(strays.count(), 0, "{transactions:?}");
        let requests = steps.matches("<send retrans=").count();
        transactions.sort_unstable();
        transactions.dedup();
        assert!(transactions.len() >= requests, "{transactions:?}");
    }
}
