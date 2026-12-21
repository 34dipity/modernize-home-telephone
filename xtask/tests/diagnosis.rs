use anyhow::{Context, anyhow};
use xtask::{
    diagnosis::verdict,
    manager::{CALL_RELEASE_SCHEMA, Image, RUSTERISK_RELEASE_SCHEMA, Release, doctor},
};

const PARTS: [&str; 4] = ["images", "service", "containers", "phone listener"];

#[test]
fn diagnostics_fail_and_name_each_unusable_part() {
    verdict(PARTS.map(|part| (part, Ok(())))).unwrap();
    for failed in PARTS {
        let parts = PARTS.map(|part| {
            let state = if part == failed {
                Err(anyhow!("refused")).context("read the state")
            } else {
                Ok(())
            };
            (part, state)
        });
        assert_eq!(
            verdict(parts).unwrap_err().to_string(),
            format!("installation diagnostics failed: {failed}: read the state: refused")
        );
    }
}

fn diagnose(mode: Option<&str>, schema: u32, bind: Option<&str>) -> String {
    let listener = bind
        .map(|bind| format!("[udp]\ntype=transport\nprotocol=udp\nbind={bind}\n"))
        .map(|listener| ("rusterisk/pjsip.conf", listener));
    diagnose_with(mode, schema, listener)
}

fn diagnose_with(mode: Option<&str>, schema: u32, listener: Option<(&str, String)>) -> String {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().canonicalize().unwrap().join("installation");
    let config = directory.join("config");
    for gateway in ["rusterisk", "gateway"] {
        std::fs::create_dir_all(config.join(gateway)).unwrap();
    }
    std::fs::write(
        config.join("homephone.toml"),
        format!(
            "{}instance_id = '{}'\nlisten = '127.0.0.1:1'\ndata_dir = '{}'\n",
            mode.map(|mode| format!("mode = '{mode}'\n"))
                .unwrap_or_default(),
            uuid::Uuid::new_v4(),
            directory.join("data").display()
        ),
    )
    .unwrap();
    std::fs::write(
        config.join("secrets.env"),
        format!("HOMEPHONE_API_TOKEN={}\n", "a".repeat(32)),
    )
    .unwrap();
    let image = |reference: &str| Image {
        reference: reference.into(),
        fingerprint: "b".repeat(64),
    };
    // The other architecture ends the image check before it starts a container engine.
    let release = Release {
        schema,
        source: "a".repeat(64),
        architecture: "amd64".into(),
        app: image("app:pinned"),
        gateway: image("gateway:pinned"),
    };
    std::fs::write(
        config.join("images.json"),
        serde_json::to_vec(&release).unwrap(),
    )
    .unwrap();
    if let Some((name, listener)) = listener {
        std::fs::write(config.join(name), listener).unwrap();
    }
    doctor(&directory).unwrap_err().to_string()
}

#[test]
fn the_doctor_command_reads_the_installed_phone_listener() {
    let error = diagnose(
        Some("production"),
        RUSTERISK_RELEASE_SCHEMA,
        Some("0.0.0.0:5060"),
    );
    assert!(
        error.contains("phone listener: phones can't use bind=0.0.0.0:5060"),
        "{error}"
    );
    let error = diagnose(
        Some("production"),
        RUSTERISK_RELEASE_SCHEMA,
        Some("192.0.2.10:5060"),
    );
    assert!(!error.contains("phone listener"), "{error}");
    let error = diagnose(Some("production"), RUSTERISK_RELEASE_SCHEMA, None);
    assert!(error.contains("phone listener: read"), "{error}");
}

#[test]
fn only_a_lab_accepts_a_listener_on_its_own_computer() {
    let local = Some("127.0.0.1:5060");
    let error = diagnose(Some("production"), RUSTERISK_RELEASE_SCHEMA, local);
    assert!(
        error.contains("phone listener: phones can't use bind=127.0.0.1:5060"),
        "{error}"
    );
    let error = diagnose(Some("lab"), RUSTERISK_RELEASE_SCHEMA, local);
    assert!(!error.contains("phone listener"), "{error}");
    // The app uses lab mode when the installation names none.
    let error = diagnose(None, RUSTERISK_RELEASE_SCHEMA, local);
    assert!(!error.contains("phone listener"), "{error}");
}

#[test]
fn the_doctor_command_reads_the_listener_of_the_call_gateway() {
    let diagnose = |mode, sip: &str| {
        let settings = format!("sip = \"{sip}\"\nhttp = \"127.0.0.1:8088\"\n");
        let listener = Some(("gateway/rusterisk.toml", settings));
        diagnose_with(Some(mode), CALL_RELEASE_SCHEMA, listener)
    };
    for sip in ["0.0.0.0:5060", "127.0.0.1:5060", "gateway", ""] {
        let error = diagnose("production", sip);
        let expected = format!(
            "phone listener: phones can't use sip=\"{sip}\" in config/gateway/rusterisk.toml"
        );
        assert!(error.contains(&expected), "{error}");
    }
    for (mode, sip) in [("production", "192.0.2.10:5060"), ("lab", "127.0.0.1:5060")] {
        let error = diagnose(mode, sip);
        assert!(!error.contains("phone listener"), "{error}");
    }
    let error = diagnose_with(Some("production"), CALL_RELEASE_SCHEMA, None);
    assert!(error.contains("phone listener: read"), "{error}");
}

#[test]
fn an_asterisk_release_needs_no_rusterisk_listener() {
    let error = diagnose(Some("production"), 1, None);
    assert!(!error.contains("phone listener"), "{error}");
}

#[test]
fn diagnostics_report_every_unusable_part_at_once() {
    let error = verdict(PARTS.map(|part| (part, Err(anyhow!("missing"))))).unwrap_err();
    for part in PARTS {
        assert!(
            error.to_string().contains(&format!("{part}: missing")),
            "{error}"
        );
    }
}
