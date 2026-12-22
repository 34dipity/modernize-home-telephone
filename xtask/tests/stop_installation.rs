#![cfg(unix)]

mod support;

use std::{
    io::Write as _,
    net::TcpListener,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
};
use xtask::manager::{CALL_RELEASE_SCHEMA, Image, Installation, Release, stop};

const PRIVATE_EXECUTABLE_MODE: u32 = 0o700;
const INSTANCE: &str = "00000000-0000-0000-0000-000000000001";
const DOCKER: &str = r#"#!/bin/sh
printf '%s %s\n' "$1" "$4" >> "$HOMEPHONE_DOCKER_LOG"
if [ "$1" = container ]; then
  printf '[{"Config":{"Labels":{"homephone.instance":"%s"}},"State":{"Running":%s}}]' \
    00000000-0000-0000-0000-000000000001 "$HOMEPHONE_GATEWAY_RUNS"
fi
"#;

fn install(root: &Path, listen: std::net::SocketAddr) -> PathBuf {
    let directory = root.join("telephone");
    std::fs::create_dir_all(directory.join("config")).unwrap();
    std::fs::create_dir(directory.join("run")).unwrap();
    let image = |name: &str| Image {
        reference: format!("{name}:pinned"),
        fingerprint: "b".repeat(64),
    };
    let release = Release {
        schema: CALL_RELEASE_SCHEMA,
        source: "a".repeat(64),
        architecture: "arm64".into(),
        app: image("app"),
        gateway: image("gateway"),
    };
    let data = directory.join("data");
    let settings = format!(
        "instance_id = '{INSTANCE}'\nlisten = '{listen}'\ndata_dir = '{}'\n",
        data.display()
    );
    for (name, content) in [
        ("homephone.toml", settings),
        (
            "secrets.env",
            format!("HOMEPHONE_API_TOKEN={}\n", "a".repeat(32)),
        ),
        ("images.json", serde_json::to_string(&release).unwrap()),
    ] {
        std::fs::write(directory.join("config").join(name), content).unwrap();
    }
    directory
}

/// Stops an installation whose server misses the calls of the gateway.
fn stopped(gateway_runs: bool) -> (Option<String>, String) {
    observed("stop_child", gateway_runs, |request| {
        let refused = request.contains("refuse_calls");
        (if refused { 503 } else { 204 }, String::new())
    })
}

/// Runs a child test against an installation whose server gives the answers.
/// Returns the error and the commands that reached the container engine.
fn observed(
    child: &str,
    gateway_runs: bool,
    mut answer: impl FnMut(&str) -> (u16, String) + Send + 'static,
) -> (Option<String>, String) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().canonicalize().unwrap();
    let docker = path.join("docker");
    std::fs::write(&docker, DOCKER).unwrap();
    let mode = std::fs::Permissions::from_mode(PRIVATE_EXECUTABLE_MODE);
    std::fs::set_permissions(&docker, mode).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let directory = install(&path, listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let request = support::read_request(&mut socket);
            let (status, body) = answer(&String::from_utf8(request).unwrap());
            write!(
                socket,
                "HTTP/1.1 {status} Result\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let mut paths = vec![path.clone()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let log = path.join("docker.log");
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", child, "--nocapture"])
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env_remove("HOMEPHONE_CONTAINER_ENGINE")
        .env("HOMEPHONE_DOCKER_LOG", &log)
        .env("HOMEPHONE_GATEWAY_RUNS", gateway_runs.to_string())
        .env("HOMEPHONE_STOPPED_INSTALLATION", &directory)
        .output()
        .unwrap();
    let report = String::from_utf8(output.stderr).unwrap();
    let commands = std::fs::read_to_string(log).unwrap_or_default();
    ((!output.status.success()).then_some(report), commands)
}

#[test]
fn stop_child() {
    if let Some(directory) = std::env::var_os("HOMEPHONE_STOPPED_INSTALLATION") {
        stop(Path::new(&directory)).unwrap();
    }
}

#[test]
fn a_running_gateway_with_unknown_calls_never_stops() {
    let (error, commands) = stopped(true);
    let error = error.unwrap();
    let advice = "stop the container homephone-00000000000000000000000000000001-gateway first";
    assert!(error.contains(advice), "{error}");
    assert!(!commands.contains("stop "), "{commands}");
}

#[test]
fn an_installation_stops_after_its_gateway_already_stopped() {
    let (error, commands) = stopped(false);
    assert_eq!(error, None);
    let stops = commands.lines().filter(|line| line.starts_with("stop "));
    assert_eq!(stops.count(), 3, "{commands}");
}

#[test]
fn restart_child() {
    if let Some(directory) = std::env::var_os("HOMEPHONE_STOPPED_INSTALLATION") {
        let installation = Installation::open(Path::new(&directory)).unwrap();
        installation.restart_gateway().unwrap();
    }
}

#[test]
fn a_restarted_gateway_serves_the_home_again_before_the_next_call() {
    let (check, checks) = std::sync::mpsc::channel();
    let mut answers = [503, 204].into_iter();
    let (error, commands) = observed("restart_child", true, move |request| {
        if request.starts_with("GET /api/status ") {
            return (200, format!("{{\"instance_id\":\"{INSTANCE}\"}}"));
        }
        check.send(()).unwrap();
        (answers.next().unwrap(), String::new())
    });
    assert_eq!(error, None);
    let restarts = commands.lines().filter(|line| line.starts_with("restart "));
    let gateway = "restart homephone-00000000000000000000000000000001-gateway";
    assert_eq!(restarts.collect::<Vec<_>>(), [gateway]);
    assert_eq!(checks.try_iter().count(), 2);
}
