#![cfg(unix)]

use std::{os::unix::fs::PermissionsExt as _, path::Path, process::Command, time::Duration};
use xtask::sip_fixture::{CallerLine, LabCall};

const PRIVATE_EXECUTABLE_MODE: u32 = 0o700;
// Every caller that this command starts stays on the line.
const DOCKER: &str = r#"#!/bin/sh
printf '%s\n' "$1" >> "$HOMEPHONE_DOCKER_LOG"
case "$1" in
  image) printf 'sha256:%064d\n' 0 ;;
  inspect) printf '%s\n' '{"Running":true}' ;;
esac
"#;

const COMPLETED: &str =
    "IncomingCall(C);OutgoingCall(C);SuccessfulCall(C);FailedCall(C);CurrentCall;\n0;1;1;0;0;\n";

fn commands(log: &Path) -> String {
    std::fs::read_to_string(log).unwrap()
}

#[test]
fn a_second_caller_never_cuts_off_the_first() {
    run_with_docker("caller_line_child");
}

#[test]
fn a_gateway_that_stays_down_never_gets_the_abandoned_call() {
    run_with_docker("stopped_gateway_child");
}

#[test]
fn stopped_gateway_child() {
    let Some(log) = std::env::var_os("HOMEPHONE_DOCKER_LOG") else {
        return;
    };
    let log = Path::new(&log);
    let directory = log.with_file_name("abandoned");
    std::fs::create_dir(&directory).unwrap();
    for telephone in ["handset-registration", "handset", "handset-departure"] {
        std::fs::write(directory.join(format!("{telephone}.csv")), COMPLETED).unwrap();
    }
    let callers = log.with_file_name("callers");
    let mut telephones = 0;
    let refused = CallerLine::new(&callers, "line-password".into())
        .abandon_after(&directory, || {
            let started = commands(log);
            telephones = started.lines().filter(|command| *command == "run").count();
            anyhow::bail!("the gateway stayed down")
        })
        .unwrap_err()
        .to_string();
    assert_eq!(refused, "the gateway stayed down");
    assert_eq!(telephones, 2);
    assert!(!callers.exists());
}

fn run_with_docker(child: &str) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let docker = root.join("docker");
    std::fs::write(&docker, DOCKER).unwrap();
    let mode = std::fs::Permissions::from_mode(PRIVATE_EXECUTABLE_MODE);
    std::fs::set_permissions(&docker, mode).unwrap();
    let mut paths = vec![root.to_owned()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", child, "--nocapture"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("HOMEPHONE_DOCKER_LOG", root.join("docker.log"))
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{report}");
}

#[test]
fn caller_line_child() {
    let Some(log) = std::env::var_os("HOMEPHONE_DOCKER_LOG") else {
        return;
    };
    let log = Path::new(&log);
    let call = || LabCall::new("1", Duration::from_secs(30), Duration::from_secs(30)).unwrap();
    let mut line = CallerLine::new(&log.with_file_name("callers"), "line-password".into());
    line.dial(&call()).unwrap();
    let refused = line.dial(&call()).unwrap_err().to_string();
    assert_eq!(refused, "another caller is still on the line");
    assert!(!commands(log).lines().any(|command| command == "rm"));
    drop(line);
    assert!(commands(log).lines().any(|command| command == "rm"));
}
