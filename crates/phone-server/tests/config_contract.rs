use phone_server::config::{Config, Mode, valid_number};

const OLD_GATEWAY: &str = "[ari]
url = 'http://127.0.0.1:8088/ari/'
username = 'homephone'
password_env = 'HOMEPHONE_ARI_PASSWORD'
application = 'homephone'
[sip]
browser_endpoint = 'Local/browser@home-endpoint'
handset_endpoint = 'PJSIP/handset'
carrier_endpoint = 'fxo'
";

#[test]
fn the_settings_of_the_old_gateway_load_and_disappear() {
    let config: Config = toml::from_str(OLD_GATEWAY).unwrap();
    config.validate().unwrap();
    let written = toml::to_string(&config).unwrap();
    assert!(!written.contains("[ari]"), "{written}");
    assert!(!written.contains("_endpoint"), "{written}");
}

#[test]
fn a_changed_setting_of_the_old_gateway_never_disappears_unnoticed() {
    for (kept, changed) in [
        ("8088", "9099"),
        ("username = 'homephone'", "username = 'office'"),
        ("HOMEPHONE_ARI_PASSWORD", "OFFICE_PASSWORD"),
        ("application = 'homephone'", "application = 'office'"),
        ("Local/browser@home-endpoint", "PJSIP/office"),
        ("PJSIP/handset", "PJSIP/office"),
        ("fxo", "office"),
    ] {
        let config: Config = toml::from_str(&OLD_GATEWAY.replace(kept, changed)).unwrap();
        let refusal = config.validate().unwrap_err().to_string();
        assert!(
            refusal.contains("the gateway no longer reads"),
            "{changed}: {refusal}"
        );
    }
    let lab = OLD_GATEWAY.replace("fxo", "lab-carrier");
    let lab: Config =
        toml::from_str(&lab.replace("Local/browser@home-endpoint", "PJSIP/browser")).unwrap();
    lab.validate().unwrap();
}

#[test]
fn a_recording_section_without_limits_allows_two_hours() {
    use phone_server::config::CallRecording;
    let section = "enabled = true\ngateway_spool_dir = '/tmp/spool'\n";
    let default: CallRecording = toml::from_str(section).unwrap();
    assert_eq!(default.max_seconds, 7200);
    assert_eq!(default.maximum_bytes(), 115_204_096);
    let shorter: CallRecording = toml::from_str(&format!("{section}max_seconds = 60\n")).unwrap();
    assert_eq!(shorter.maximum_bytes(), 964_096);
}

#[test]
fn an_archive_section_without_a_port_uses_the_file_sharing_port() {
    use phone_server::config::Nas;
    let section = "archive_id = '36b82de3-b456-44b3-bd31-d7c2fe71f460'\nserver = 'nas.invalid'\nshare = 'home'\ndirectory = 'telephone'\nusername_env = 'NAS_USERNAME'\npassword_env = 'NAS_PASSWORD'\n";
    let default: Nas = toml::from_str(section).unwrap();
    assert_eq!(default.port, 445);
}

#[cfg(feature = "plugin-nas")]
#[test]
fn nas_directory_segments_match_the_archive_adapters_input_limits() {
    let mut config = Config {
        data_dir: "/srv/telephone/data".into(),
        ..Config::default()
    };
    config.ai.provider = "disabled".into();
    config.storage.retention_days = 0;
    config.recording = Some(phone_server::config::CallRecording {
        enabled: true,
        max_seconds: 7200,
        gateway_spool_dir: "/tmp/spool".into(),
        nas: Some(phone_server::config::Nas {
            archive_id: uuid::Uuid::new_v4(),
            server: "nas.invalid".into(),
            share: "home".into(),
            directory: "a".repeat(128),
            port: 445,
            username_env: "NAS_USERNAME".into(),
            password_env: "NAS_PASSWORD".into(),
        }),
    });
    config.validate().unwrap();
    config
        .recording
        .as_mut()
        .unwrap()
        .nas
        .as_mut()
        .unwrap()
        .directory
        .push('a');
    assert!(config.validate().is_err());
    config
        .recording
        .as_mut()
        .unwrap()
        .nas
        .as_mut()
        .unwrap()
        .directory
        .pop();
    config.validate().unwrap();
    config.data_dir = ".local/data".into();
    assert!(
        config.validate().is_err(),
        "the NAS adapter needs absolute local paths"
    );
}

#[test]
fn production_accepts_explicit_local_calls_with_ai_off() {
    let config: Config = toml::from_str(
        "mode = 'production'\npublic_origin = 'https://phone.example.ts.net'\n[ai]\nprovider = 'disabled'\n",
    ).unwrap();
    config.validate().unwrap();
}

#[cfg(feature = "plugin-ntfy")]
#[test]
fn ntfy_is_optional_and_accepts_the_private_server_configuration() {
    let config: Config = toml::from_str(
        "[notifications.ntfy]\nserver = 'https://notify.example.ts.net:10443'\ntopic = 'home-status'\n",
    )
    .unwrap();
    assert!(config.validate().is_ok());
    assert!(Config::default().validate().is_ok());
}

#[cfg(feature = "plugin-ntfy")]
#[test]
fn ntfy_configuration_refuses_ambiguous_origins_topics_and_secret_names() {
    let baseline: Config = toml::from_str(
        "[notifications.ntfy]\nserver = 'https://notify.example.ts.net:10443'\ntopic = 'home-status'\n",
    )
    .unwrap();
    for server in [
        "http://notify.example.ts.net",
        "http://localhost:8081",
        "https://notify.example.ts.net/topic",
        "https://user:password@notify.example.ts.net",
        "https://notify.example.ts.net/?auth=secret",
        "https://notify.example.ts.net/#topic",
        "file:///tmp/ntfy",
        "not-a-url",
    ] {
        let mut config = baseline.clone();
        config.notifications.ntfy.as_mut().unwrap().server = server.into();
        assert!(config.validate().is_err(), "{server}");
    }
    for topic in ["", "home/status", "home status", "着信", &"a".repeat(65)] {
        let mut config = baseline.clone();
        config.notifications.ntfy.as_mut().unwrap().topic = topic.into();
        assert!(config.validate().is_err());
    }
    for topic in ["a", "Home-status_1", &"a".repeat(64)] {
        let mut config = baseline.clone();
        config.notifications.ntfy.as_mut().unwrap().topic = topic.into();
        assert!(config.validate().is_ok());
    }
    for name in ["", "lowercase", "TOKEN-NAME", "TOKEN\n"] {
        let mut config = baseline.clone();
        config.notifications.ntfy.as_mut().unwrap().token_env = name.into();
        assert!(config.validate().is_err());
    }
    for server in ["http://127.0.0.1:8081", "http://[::1]:8081"] {
        let mut config = baseline.clone();
        config.notifications.ntfy.as_mut().unwrap().server = server.into();
        assert!(config.validate().is_ok());
        config.mode = Mode::Production;
        config.ai.provider = "openai".into();
        config.ai.reception = Some(false);
        config.public_origin = "https://phone.example.ts.net".into();
        assert!(config.validate().is_err());
    }
}

#[test]
fn lab_is_local_and_requires_no_cloud_credentials() {
    let config = Config::default();
    assert!(config.validate().is_ok());
    assert_eq!(config.mode, Mode::Lab);
    assert!(config.listen.ip().is_loopback());
    assert_eq!(config.storage.retention_days, 30);
    assert_eq!(config.storage.recording_limit_bytes, 4_294_967_296);
}

#[test]
fn production_rejects_mock_ai_and_untrusted_http_access() {
    let mut config = Config {
        mode: Mode::Production,
        ..Config::default()
    };
    assert!(config.validate().is_err());
    config.ai.provider = if cfg!(feature = "plugin-ai") {
        "openai"
    } else {
        "disabled"
    }
    .into();
    config.ai.reception = Some(false);
    config.public_origin = "https://phone.example.ts.net".into();
    assert!(config.validate().is_ok());
    config.ai.provider = "disabled".into();
    config.listen = "0.0.0.0:8787".parse().unwrap();
    assert!(config.validate().is_err());
}

#[cfg(feature = "plugin-ai")]
#[test]
fn settings_that_ask_for_the_ai_reception_are_refused_with_the_setting_to_change() {
    for (settings, refused) in [
        ("provider = 'openai'", true),
        ("provider = 'openai'\nreception = true", true),
        ("provider = 'mock'\nreception = true", true),
        ("provider = 'disabled'\nreception = true", true),
        ("provider = 'openai'\nreception = false", false),
        ("provider = 'mock'", false),
        ("provider = 'disabled'", false),
    ] {
        let config: Config = toml::from_str(&format!("[ai]\n{settings}\n")).unwrap();
        let error = config.validate().err().map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            refused.then_some("the telephone no longer answers calls with the AI reception; set ai.reception to false to keep transcripts and summaries"),
            "{settings}"
        );
    }
}

#[test]
fn configurations_from_earlier_releases_keep_loading_without_user_lists() {
    let config: Config = toml::from_str(
        "mode = 'production'\npublic_origin = 'https://phone.example.ts.net'\nallowed_users = ['person@example.com']\n[ai]\nprovider = 'disabled'\n",
    )
    .unwrap();
    config.validate().unwrap();
    assert!(!toml::to_string(&config).unwrap().contains("allowed_users"));
    assert!(toml::from_str::<Config>("allowed_users = 'person@example.com'").is_err());
}

#[test]
fn malformed_configuration_is_refused_instead_of_ignored() {
    assert!(toml::from_str::<Config>("retentoin_days = 30").is_err());
    let mut config = Config::default();
    config.timers.ringing_seconds = 0;
    assert!(config.validate().is_err());
    config.timers.ringing_seconds = 30;
    config.ai.provider = "unknown".into();
    assert!(config.validate().is_err());
}

#[test]
fn the_ringing_limit_stays_under_the_limit_of_the_gateway() {
    let mut config = Config::default();
    config.timers.ringing_seconds = phone_core::home::RING_SECONDS - 1;
    config.validate().unwrap();
    config.timers.ringing_seconds = phone_core::home::RING_SECONDS;
    let refused = config.validate().unwrap_err().to_string();
    assert_eq!(refused, "ringing_seconds must be less than 60");
}

#[test]
fn dialed_numbers_cannot_inject_sip_or_dialplan_syntax() {
    for number in ["0", "0312345678", "+81312345678"] {
        assert!(valid_number(number), "{number}");
    }
    for number in [
        "",
        "+",
        "++81",
        "sip:a@b",
        "123/../../x",
        "123&456",
        "12;system",
        "１２３",
        "123\r\n",
        " 123",
        "123 ",
    ] {
        assert!(!valid_number(number), "{number}");
    }
    assert!(!valid_number(&"1".repeat(33)));
}
