use anyhow::{Context as _, ensure};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

// The documentation network of RFC 5737 gives each participant the address of a real installation.
const SUBNET: &str = "192.0.2.0/24";
pub(super) const GATEWAY: &str = "192.0.2.10";
pub(super) const ADAPTER: &str = "192.0.2.20";
pub(super) const HANDSET: &str = "192.0.2.30";

const SANDBOX: &[&str] = &[
    "--workdir",
    "/tmp",
    "--read-only",
    "--tmpfs",
    "/tmp:rw,nosuid,nodev,size=16m",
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
];

const DOCKER_HANGS: Duration = Duration::from_secs(30);

// Rusterisk reports this warning and keeps its other calls.
const UNDELIVERED: &str = "signaling datagram not sent";

/// A container or network that the fixture created and has to remove.
struct Owned {
    removal: &'static [&'static str],
    name: String,
    removed: bool,
}

impl Owned {
    fn new(removal: &'static [&'static str], role: &str) -> Self {
        Self {
            removal,
            name: format!("homephone-sip-{role}-{}", uuid::Uuid::new_v4()),
            removed: false,
        }
    }

    fn container(role: &str) -> Self {
        Self::new(&["rm", "--force"], role)
    }

    fn remove_with(
        &mut self,
        remove: impl FnOnce(&[&str]) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        if !self.removed {
            remove(&[self.removal, &[&self.name]].concat())?;
            self.removed = true;
        }
        Ok(())
    }

    fn remove(&mut self) -> anyhow::Result<()> {
        self.remove_with(|arguments| crate::operations::run("docker", arguments))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if let Err(error) = self.remove() {
            eprintln!("SIP fixture cleanup failed: {error:#}");
        }
    }
}

/// A network without other hosts, so the gateway can keep the addresses and ports that it ships with.
pub(super) struct PrivateNetwork {
    network: Owned,
    directory: PathBuf,
    image: String,
    user: String,
}

impl PrivateNetwork {
    pub(super) fn create(directory: &Path) -> anyhow::Result<Self> {
        use std::os::unix::fs::MetadataExt as _;
        let directory = directory.canonicalize()?;
        let metadata = std::fs::metadata(&directory)?;
        let image = super::image()?;
        let network = Owned::new(&["network", "rm"], "network");
        crate::operations::run(
            "docker",
            &[
                "network",
                "create",
                "--internal",
                "--subnet",
                SUBNET,
                &network.name,
            ],
        )?;
        Ok(Self {
            network,
            directory,
            image,
            user: format!("{}:{}", metadata.uid(), metadata.gid()),
        })
    }

    pub(super) fn gateway(&self, image: &str, settings: &str) -> anyhow::Result<Gateway> {
        std::fs::write(
            self.directory.join("config/gateway/rusterisk.toml"),
            settings,
        )?;
        let container = Owned::container("gateway");
        crate::operations::start_gateway_on(
            &["--network", &self.network.name, "--ip", GATEWAY],
            &self.directory,
            image,
            &container.name,
            crate::manager::CALL_RELEASE_SCHEMA,
        )?;
        let observer = Owned::container("observer");
        crate::operations::run(
            "docker",
            &[
                &["run", "--detach", "--name", &observer.name] as &[&str],
                &["--network", &format!("container:{}", container.name)],
                &["--user", &self.user],
                SANDBOX,
                &["--entrypoint", "sleep", &self.image, "600"],
            ]
            .concat(),
        )?;
        let gateway = Gateway {
            observer,
            container,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while gateway.channels().is_err() {
            ensure!(
                Instant::now() < deadline,
                "isolated gateway did not become ready"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(gateway)
    }

    /// Starts SIPp at one address, and `role` holds the options that only a caller or an answerer needs.
    pub(super) fn client(
        &self,
        name: &str,
        address: &str,
        role: &[&str],
        scenario: &str,
        limit: Duration,
    ) -> anyhow::Result<Client> {
        let dialog = uuid::Uuid::new_v4().simple().to_string();
        let [scenario_file, log, report] =
            ["xml", "log", "csv"].map(|kind| self.directory.join(format!("{name}.{kind}")));
        crate::operations::private_file(&scenario_file, scenario.as_bytes())?;
        let output = std::fs::File::create(&log)?;
        let container = Owned::container("client");
        let child = Command::new("docker")
            .args(["run", "--name", &container.name])
            .args(["--network", &self.network.name, "--ip", address])
            .args(["--user", &self.user])
            .args(SANDBOX)
            .arg("--mount")
            .arg(format!(
                "type=bind,source={},target=/artifacts",
                self.directory.display()
            ))
            .arg(&self.image)
            .args(role)
            .args(["-sf", &format!("/artifacts/{name}.xml")])
            .args(["-i", address, "-p", "5060", "-mi", address, "-mp", "16000"])
            .args(["-rtp_echo", "-m", "1", "-nostdin"])
            .args(["-cid_str", &format!("{dialog}-%u")])
            .args(["-timeout", &format!("{}s", limit.as_secs())])
            .args(["-timeout_error", "-trace_stat", "-fd", "1"])
            .args(["-stf", &format!("/artifacts/{name}.csv")])
            .stdout(Stdio::from(output.try_clone()?))
            .stderr(Stdio::from(output))
            .spawn()?;
        Ok(Client {
            container,
            child,
            deadline: Instant::now() + limit + DOCKER_HANGS,
            artifacts: [scenario_file, log, report],
        })
    }

    pub(super) fn remove(mut self) -> anyhow::Result<()> {
        self.network.remove()
    }
}

pub(super) struct Gateway {
    // The observer shares the gateway's network, so it has to go first.
    observer: Owned,
    container: Owned,
}

impl Gateway {
    /// Reads the calls from inside the gateway's network, where the shipped HTTP listener answers.
    pub(super) fn channels(&self) -> anyhow::Result<serde_json::Value> {
        let result = Command::new("docker")
            .args(["exec", &self.observer.name, "curl"])
            .args(["--silent", "--show-error", "--fail", "--max-time", "1"])
            .arg("--user")
            .arg(format!(
                "{}:{}",
                phone_core::home::RECORDINGS_ACCOUNT,
                super::authentication::ARI_PASSWORD
            ))
            .arg("http://127.0.0.1:8088/rusterisk/diagnostics/channels")
            .output()?;
        ensure!(result.status.success(), "the gateway lists no channels");
        Ok(serde_json::from_slice(&result.stdout)?)
    }

    pub(super) fn await_call(&self) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.channels()?.as_array().is_none_or(Vec::is_empty) {
            ensure!(Instant::now() < deadline, "the gateway admitted no call");
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    /// Removes the gateway from its network until it failed to send a message.
    pub(super) fn interrupt(&self, network: &PrivateNetwork) -> anyhow::Result<()> {
        let [network, gateway] = [&network.network.name, &self.container.name];
        crate::operations::run("docker", &["network", "disconnect", network, gateway])?;
        let deadline = Instant::now() + Duration::from_secs(20);
        while !self.log()?.contains(UNDELIVERED) {
            let state = self.inspect()?;
            ensure!(
                state["RestartCount"] == 0 && state["State"]["Running"] == true,
                "the gateway ended after a message that it could not send"
            );
            ensure!(
                Instant::now() < deadline,
                "the gateway sent every message without a network"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        crate::operations::run(
            "docker",
            &["network", "connect", "--ip", GATEWAY, network, gateway],
        )
    }

    fn inspect(&self) -> anyhow::Result<serde_json::Value> {
        let output = Command::new("docker")
            .args(["container", "inspect", "--format", "{{json .}}"])
            .arg(&self.container.name)
            .output()?;
        ensure!(output.status.success(), "gateway inspection failed");
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    fn log(&self) -> anyhow::Result<String> {
        let output = Command::new("docker")
            .args(["logs", &self.container.name])
            .output()?;
        ensure!(output.status.success(), "the gateway log is unavailable");
        Ok(String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned())
    }

    pub(super) fn await_empty(&self, limit: Duration) -> anyhow::Result<()> {
        let deadline = Instant::now() + limit;
        while !self.channels()?.as_array().is_some_and(Vec::is_empty) {
            ensure!(
                Instant::now() < deadline,
                "SIP fixture case left an admitted call"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    pub(super) fn remove(mut self) -> anyhow::Result<()> {
        self.observer.remove()?;
        self.container.remove()
    }
}

pub(super) struct Client {
    container: Owned,
    child: Child,
    deadline: Instant,
    artifacts: [PathBuf; 3],
}

impl Client {
    /// Takes the telephone off the network during its call.
    pub(super) fn abandon(mut self) -> anyhow::Result<()> {
        self.container.remove()?;
        self.child.wait()?;
        Ok(())
    }

    /// Waits for the first counters, which SIPp writes after it binds its address.
    pub(super) fn await_listening(&mut self) -> anyhow::Result<()> {
        let [_, log, report] = &self.artifacts;
        loop {
            let ended = self.child.try_wait()?.is_some();
            if report.metadata().is_ok_and(|metadata| metadata.len() > 0) {
                return Ok(());
            }
            ensure!(
                !ended && Instant::now() < self.deadline,
                "SIPp did not start; inspect {}",
                log.display()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for SIPp, calls `observe` meanwhile, and returns the scenario, log, and counters.
    pub(super) fn finish(
        mut self,
        mut observe: impl FnMut() -> anyhow::Result<()>,
    ) -> anyhow::Result<[PathBuf; 3]> {
        let status = loop {
            observe()?;
            if let Some(status) = self.child.try_wait()? {
                break status;
            }
            if Instant::now() >= self.deadline {
                self.container.remove()?;
                self.child.wait()?;
                anyhow::bail!("SIP fixture client exceeded its bound");
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        self.container.remove()?;
        let [_, log, _] = &self.artifacts;
        ensure!(
            status.success(),
            "SIP fixture case failed; inspect {}",
            log.display()
        );
        Ok(self.artifacts)
    }
}

/// Reads the counters that a finished client wrote.
pub(super) fn counters(artifacts: &[PathBuf; 3]) -> anyhow::Result<String> {
    let [_, _, report] = artifacts;
    std::fs::read_to_string(report).with_context(|| format!("read {}", report.display()))
}

#[cfg(test)]
fn telephone(directory: &Path, script: &str) -> Client {
    let mut container = Owned::container("client");
    container.removed = true;
    let mut shell = Command::new("sh");
    shell.args(["-c", script]).current_dir(directory);
    Client {
        container,
        child: shell.spawn().unwrap(),
        deadline: Instant::now() + Duration::from_secs(30),
        artifacts: ["xml", "log", "csv"].map(|kind| directory.join(kind)),
    }
}

#[cfg(test)]
#[test]
fn a_telephone_that_starts_late_still_listens() {
    let directory = tempfile::tempdir().unwrap();
    let mut telephone = telephone(directory.path(), "sleep 6; echo counters > csv");
    telephone.deadline = Instant::now() + DOCKER_HANGS;
    assert!(telephone.await_listening().is_ok());
    telephone.finish(|| Ok(())).unwrap();
}

#[cfg(test)]
#[test]
fn a_telephone_that_ended_never_delays_the_fixture() {
    let directory = tempfile::tempdir().unwrap();
    let mut telephone = telephone(directory.path(), "exit 1");
    telephone.deadline = Instant::now() + Duration::from_secs(3);
    assert!(telephone.await_listening().is_err());
    assert!(Instant::now() < telephone.deadline);
}

#[cfg(test)]
#[test]
fn fixture_cleanup_reports_removal_failure_and_confirms_success_once() {
    let mut fixture = Owned::container("fixture");
    let name = fixture.name.clone();
    assert!(
        fixture
            .remove_with(|_| anyhow::bail!("removal failed"))
            .is_err()
    );
    fixture
        .remove_with(|arguments| {
            assert_eq!(arguments, ["rm", "--force", &name]);
            Ok(())
        })
        .unwrap();
    fixture
        .remove_with(|_| panic!("container was already removed"))
        .unwrap();
}
