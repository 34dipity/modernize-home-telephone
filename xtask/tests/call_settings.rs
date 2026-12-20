use xtask::rusterisk::{Configuration, call_settings};

fn configuration(address: &str, lab: bool) -> Configuration<'static> {
    Configuration {
        address: address.parse().unwrap(),
        ari_password: "privateAriCredential",
        browser_password: "privateBrowserCredential",
        gateway_password: "privateGatewayCredential",
        lab,
    }
}

fn settings(address: &str, lab: bool) -> toml::Value {
    toml::from_str(&call_settings(&configuration(address, lab)).unwrap()).unwrap()
}

#[test]
fn the_gateway_gives_phones_its_own_address_and_keeps_apps_on_loopback() {
    for (address, listener) in [
        ("192.0.2.10", "192.0.2.10:5060"),
        ("2001:db8::10", "[2001:db8::10]:5060"),
    ] {
        let settings = settings(address, false);
        assert_eq!(settings["sip"].as_str(), Some(listener));
        assert_eq!(settings["http"].as_str(), Some("127.0.0.1:8088"));
        assert_eq!(settings["audio_ports"]["first"].as_integer(), Some(10000));
        assert_eq!(settings["audio_ports"]["last"].as_integer(), Some(10099));
    }
    assert_eq!(
        settings("127.0.0.1", true)["sip"].as_str(),
        Some("127.0.0.1:5060")
    );
    for address in ["0.0.0.0", "::", "224.0.0.1", "127.0.0.1", "::1"] {
        assert!(
            call_settings(&configuration(address, false)).is_err(),
            "{address}"
        );
    }
}
