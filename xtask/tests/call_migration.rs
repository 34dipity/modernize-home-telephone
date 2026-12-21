use std::{fs, path::Path};
use xtask::{
    manager::{CALL_RELEASE_SCHEMA, RUSTERISK_RELEASE_SCHEMA},
    operations::prepare_gateway,
    rusterisk::{Configuration, call_settings, prepare_calls, render, write},
};

const SETTINGS: &str = "config/gateway/rusterisk.toml";
const SECRETS: &str = "HOMEPHONE_ARI_PASSWORD=privateAriCredential
HOMEPHONE_SIP_PASSWORD=privateBrowserCredential
HOMEPHONE_GATEWAY_PASSWORD=privateGatewayCredential
";

fn configuration() -> Configuration<'static> {
    Configuration {
        address: "192.0.2.10".parse().unwrap(),
        ari_password: "privateAriCredential",
        browser_password: "privateBrowserCredential",
        gateway_password: "privateGatewayCredential",
        lab: false,
    }
}

/// An installation that ran the gateway before the call API.
fn installation(directory: &Path) {
    let config = directory.join("config");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("homephone.toml"), "mode = 'production'\n").unwrap();
    fs::write(config.join("secrets.env"), SECRETS).unwrap();
    write(&config, &render(&configuration()).unwrap()).unwrap();
}

#[test]
fn an_update_derives_the_call_settings_from_the_previous_installation() {
    let root = tempfile::tempdir().unwrap();
    installation(root.path());
    let previous = root.path().join("config/rusterisk/pjsip.conf");
    let sip = fs::read(&previous).unwrap();
    prepare_calls(root.path()).unwrap();
    let settings = fs::read_to_string(root.path().join(SETTINGS)).unwrap();
    assert_eq!(settings, call_settings(&configuration()).unwrap());
    assert_eq!(fs::read(previous).unwrap(), sip);
}

#[test]
fn an_earlier_lab_gets_the_call_settings_without_its_simulated_caller() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let lab = Configuration {
        address: "127.0.0.1".parse().unwrap(),
        lab: true,
        ..configuration()
    };
    installation(root.path());
    fs::write(config.join("homephone.toml"), "mode = 'lab'\n").unwrap();
    let mut files = render(&lab).unwrap();
    let dialplan = files.get_mut("extensions.conf").unwrap();
    dialplan.push_str("[home-lab]\nexten => _.,1,Answer()\n");
    fs::remove_dir_all(config.join("rusterisk")).unwrap();
    write(&config, &files).unwrap();
    prepare_calls(root.path()).unwrap();
    let settings = fs::read_to_string(root.path().join(SETTINGS)).unwrap();
    assert_eq!(settings, call_settings(&lab).unwrap());
}

#[test]
fn an_edited_call_setting_survives_the_next_start() {
    let root = tempfile::tempdir().unwrap();
    installation(root.path());
    prepare_calls(root.path()).unwrap();
    let path = root.path().join(SETTINGS);
    let edited = fs::read_to_string(&path).unwrap() + "\n# edited\n";
    fs::write(&path, &edited).unwrap();
    prepare_calls(root.path()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    fs::remove_file(&path).unwrap();
    let error = prepare_calls(root.path()).unwrap_err().to_string();
    assert!(error.contains(SETTINGS), "{error}");
}

#[test]
fn the_listener_of_an_earlier_release_is_no_customization() {
    for bind in ["0.0.0.0:5060", "192.0.2.10"] {
        let root = tempfile::tempdir().unwrap();
        installation(root.path());
        let path = root.path().join("config/rusterisk/pjsip.conf");
        let installed = fs::read_to_string(&path).unwrap();
        let earlier = installed.replace("bind=192.0.2.10:5060", &format!("bind={bind}"));
        assert_ne!(earlier, installed);
        fs::write(&path, earlier).unwrap();
        prepare_calls(root.path()).unwrap();
        let settings = fs::read_to_string(root.path().join(SETTINGS)).unwrap();
        assert_eq!(settings, call_settings(&configuration()).unwrap());
    }
}

#[test]
fn a_customized_previous_gateway_needs_explicit_call_settings() {
    for (name, kept, changed) in [
        ("pjsip.conf", "max_contacts=1", "max_contacts=2"),
        (
            "extensions.conf",
            "Dial(PJSIP/handset,30)",
            "Dial(PJSIP/office,30)",
        ),
        ("rtp.conf", "rtpend=10099", "rtpend=10199"),
    ] {
        let root = tempfile::tempdir().unwrap();
        installation(root.path());
        let path = root.path().join("config/rusterisk").join(name);
        let custom = fs::read_to_string(&path).unwrap().replace(kept, changed);
        fs::write(&path, &custom).unwrap();
        let error = prepare_calls(root.path()).unwrap_err().to_string();
        assert!(error.contains(name) && error.contains(SETTINGS), "{error}");
        assert!(!root.path().join("config/gateway").exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);
    }
}

#[test]
fn an_asterisk_installation_also_gets_the_call_settings() {
    let root = tempfile::tempdir().unwrap();
    installation(root.path());
    let config = root.path().join("config");
    fs::remove_dir_all(config.join("rusterisk")).unwrap();
    for (name, body) in xtask::asterisk::render(&configuration()).unwrap() {
        fs::write(config.join(name), body).unwrap();
    }
    prepare_calls(root.path()).unwrap();
    let settings = fs::read_to_string(root.path().join(SETTINGS)).unwrap();
    assert_eq!(settings, call_settings(&configuration()).unwrap());
}

#[test]
fn the_call_gateway_keeps_its_data_away_from_the_previous_gateway() {
    let root = tempfile::tempdir().unwrap();
    installation(root.path());
    let mounts = prepare_gateway(root.path(), CALL_RELEASE_SCHEMA).unwrap();
    assert_eq!(
        mounts,
        [
            ("config/gateway", "/etc/rusterisk", true),
            ("gateway", "/var/lib/rusterisk", false),
            ("spool/recording", "/var/lib/rusterisk/recordings", false),
        ]
    );
    assert!(root.path().join(SETTINGS).is_file());
    assert!(root.path().join("gateway").is_dir());
    prepare_gateway(root.path(), CALL_RELEASE_SCHEMA).unwrap();
    let previous = prepare_gateway(root.path(), RUSTERISK_RELEASE_SCHEMA).unwrap();
    assert!(previous.iter().all(|(source, ..)| *source != "gateway"));
    assert!(prepare_gateway(root.path(), CALL_RELEASE_SCHEMA + 1).is_err());
}
