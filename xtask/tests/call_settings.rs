use std::collections::BTreeSet;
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

fn strings(value: &toml::Value) -> BTreeSet<&str> {
    let values = value.as_array().unwrap();
    values.iter().map(|value| value.as_str().unwrap()).collect()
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

#[test]
fn each_phone_signs_in_with_its_managed_password() {
    let settings = settings("192.0.2.10", false);
    for (kind, number, username, password) in [
        ("extensions", "201", "handset", "privateGatewayCredential"),
        ("extensions", "202", "browser", "privateBrowserCredential"),
        ("trunks", "fxo", "fxo", "privateGatewayCredential"),
    ] {
        let phone = &settings[kind][number];
        assert_eq!(phone["username"].as_str(), Some(username));
        assert_eq!(phone["password"].as_str(), Some(password));
    }
    assert_eq!(
        settings["extensions"]["202"]["webrtc"].as_bool(),
        Some(true)
    );
    assert!(settings["extensions"]["201"].get("webrtc").is_none());
    assert!(
        settings["trunks"]["fxo"].get("contact").is_none(),
        "the adapter registers its own address"
    );
    let mut unsafe_password = configuration("192.0.2.10", false);
    unsafe_password.gateway_password = "secret\"\n[applications.other]";
    assert!(call_settings(&unsafe_password).is_err());
}

#[test]
fn an_incoming_call_rings_the_handset_without_the_telephone_server() {
    let settings = settings("192.0.2.10", false);
    let incoming: Vec<_> = settings["routes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|route| strings(&route["from"]).contains("fxo"))
        .collect();
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0]["number"].as_str(), Some("home"));
    assert_eq!(incoming[0]["application"].as_str(), Some("homephone"));
    assert_eq!(incoming[0]["destination"].as_str(), Some("201"));
    assert_eq!(
        strings(&settings["groups"]["200"]["members"]),
        BTreeSet::from(["201", "202"])
    );
}

#[test]
fn both_phones_can_dial_every_outside_number() {
    let settings = settings("192.0.2.10", false);
    let mut prefixes = BTreeSet::new();
    for route in settings["routes"].as_array().unwrap() {
        if route.get("prefix").is_none() {
            continue;
        }
        assert_eq!(strings(&route["from"]), BTreeSet::from(["201", "202"]));
        assert_eq!(route["trunk"].as_str(), Some("fxo"));
        assert_eq!(route["application"].as_str(), Some("homephone"));
        assert!(prefixes.insert(route["prefix"].as_str().unwrap()));
    }
    assert_eq!(
        prefixes,
        BTreeSet::from(["+", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"])
    );
}

#[test]
fn the_gateway_lets_the_telephone_server_end_unanswered_calls_first() {
    let settings = settings("192.0.2.10", false);
    for (kind, number) in [
        ("extensions", "201"),
        ("extensions", "202"),
        ("groups", "200"),
    ] {
        assert_eq!(settings[kind][number]["timeout"].as_integer(), Some(60));
    }
    let application = &settings["applications"]["homephone"];
    assert_eq!(application["media"].as_bool(), Some(true));
    assert_eq!(
        strings(&application["destinations"]),
        BTreeSet::from(["200", "201"])
    );
    assert_eq!(settings["management"]["read_only"].as_bool(), Some(false));
    assert_ne!(
        settings["management"]["username"].as_str(),
        Some("homephone")
    );
}
