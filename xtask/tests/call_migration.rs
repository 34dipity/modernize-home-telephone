use std::{fs, path::Path};
use xtask::rusterisk::{Configuration, call_settings, prepare_calls, render, write};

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
fn an_edited_call_setting_survives_the_next_start() {
    let root = tempfile::tempdir().unwrap();
    installation(root.path());
    prepare_calls(root.path()).unwrap();
    let path = root.path().join(SETTINGS);
    let edited = fs::read_to_string(&path).unwrap()
        + "
# edited
";
    fs::write(&path, &edited).unwrap();
    prepare_calls(root.path()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    fs::remove_file(&path).unwrap();
    let error = prepare_calls(root.path()).unwrap_err().to_string();
    assert!(error.contains(SETTINGS), "{error}");
}
