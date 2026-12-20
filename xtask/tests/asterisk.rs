use xtask::asterisk::{Configuration, render};

#[test]
fn rusterisk_configuration_uses_explicit_authenticated_transports() {
    let files = xtask::rusterisk::render(&Configuration {
        address: "127.0.0.1".parse().unwrap(),
        ari_password: "privateAriCredential",
        browser_password: "privateBrowserCredential",
        gateway_password: "privateGatewayCredential",
        lab: true,
    })
    .unwrap();
    let sip = &files["pjsip.conf"];
    for (endpoint, transport) in [("fxo", "udp"), ("handset", "udp"), ("browser", "ws")] {
        assert!(sip.contains(&format!(
            "[{endpoint}]\ntype=endpoint\ntransport={transport}\n"
        )));
        assert!(sip.contains(&format!("auth={endpoint}-auth\n")));
        assert!(sip.contains(&format!(
            "[{endpoint}]\ntype=aor\nmax_contacts=1\nremove_existing=yes\n"
        )));
    }
    assert!(sip.contains("[lab-carrier]\n"));
    assert!(!sip.contains("[lab-caller]"));
    assert!(!files["extensions.conf"].contains("[home-lab]"));
    assert!(!sip.contains("type=global"));
    assert!(!files["rtp.conf"].contains("icesupport="));
    assert!(files["musiconhold.conf"].contains("directory=moh\n"));
}

#[test]
fn the_production_gateway_listens_on_the_address_it_gives_to_phones() {
    let sip = |address: &str| {
        xtask::rusterisk::render(&Configuration {
            address: address.parse().unwrap(),
            ari_password: "privateAriCredential",
            browser_password: "privateBrowserCredential",
            gateway_password: "privateGatewayCredential",
            lab: false,
        })
        .map(|files| files["pjsip.conf"].clone())
    };
    for (address, bind) in [
        ("192.0.2.10", "192.0.2.10:5060"),
        ("2001:db8::10", "[2001:db8::10]:5060"),
    ] {
        let sip = sip(address).unwrap();
        let transport = sip.split("[ws]").next().unwrap();
        assert!(
            transport.lines().any(|line| line == format!("bind={bind}")),
            "{transport}"
        );
    }
    for address in [
        "0.0.0.0",
        "::",
        "224.0.0.1",
        "ff02::1",
        "127.0.0.1",
        "::1",
        "255.255.255.255",
        "::ffff:0.0.0.0",
        "::ffff:224.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:255.255.255.255",
    ] {
        assert!(sip(address).is_err(), "{address}");
    }
}

#[test]
fn an_installed_phone_listener_needs_an_address_that_phones_can_use() {
    let installed = |bind: &str| {
        format!(
            "[udp]\ntype=transport\nprotocol=udp\n{bind}\n[ws]\ntype=transport\nprotocol=ws\nbind=0.0.0.0\n"
        )
    };
    for bind in [
        "bind=192.0.2.10:5060",
        "bind = 192.0.2.10 ; the Ethernet address",
        "bind=[2001:db8::10]:5060",
        "bind=2001:db8::10",
    ] {
        for lab in [false, true] {
            xtask::rusterisk::check_phone_listener(&installed(bind), lab).unwrap();
        }
    }
    for bind in [
        "bind=127.0.0.1:5060",
        "bind=[::1]:5060",
        "bind=[::ffff:127.0.0.1]:5060",
    ] {
        xtask::rusterisk::check_phone_listener(&installed(bind), true).unwrap();
        assert!(
            xtask::rusterisk::check_phone_listener(&installed(bind), false).is_err(),
            "{bind}"
        );
    }
    for bind in [
        "bind=0.0.0.0:5060",
        "bind=0.0.0.0",
        "bind=[::]:5060",
        "bind=::",
        "bind=[::ffff:0.0.0.0]:5060",
        "bind=224.0.0.1:5060",
        "bind=255.255.255.255:5060",
        "bind=gateway",
        "",
    ] {
        let error = xtask::rusterisk::check_phone_listener(&installed(bind), true).unwrap_err();
        assert!(
            format!("{error:#}").contains("config/rusterisk/pjsip.conf"),
            "{bind}: {error:#}"
        );
    }
    assert!(xtask::rusterisk::check_phone_listener("", true).is_err());
    let duplicate = installed("bind=192.0.2.10:5060").repeat(2);
    assert!(xtask::rusterisk::check_phone_listener(&duplicate, true).is_err());
}

#[test]
fn rendered_gateway_has_authenticated_ports_and_native_fallback() {
    let mut config = Configuration {
        address: "192.0.2.10".parse().unwrap(),
        ari_password: "privateAriCredential",
        browser_password: "privateBrowserCredential",
        gateway_password: "privateGatewayCredential",
        lab: true,
    };
    let lab = render(&config).unwrap();
    assert!(lab["pjsip.conf"].contains("webrtc=yes"));
    assert!(lab["pjsip.conf"].contains("external_media_address=192.0.2.10"));
    assert!(lab["http.conf"].contains("bindaddr=127.0.0.1"));
    assert!(lab["extensions.conf"].contains("Dial(PJSIP/handset,30)"));
    assert!(lab["pjsip.conf"].contains("[lab-carrier]"));
    assert!(!lab["pjsip.conf"].contains("[lab-caller]"));
    assert!(!lab["extensions.conf"].contains("[home-lab]"));
    assert!(!lab["pjsip.conf"].lines().any(|line| line == "allow=all"));
    config.lab = false;
    let production = render(&config).unwrap();
    assert!(!production["extensions.conf"].contains("[home-lab]"));
    for endpoint in ["fxo", "handset", "browser"] {
        assert!(production["pjsip.conf"].contains(&format!(
            "[{endpoint}]\ntype=endpoint\nidentify_by=auth_username,username\n"
        )));
    }
    assert!(!production["pjsip.conf"].contains("type=identify"));
    assert!(lab["pjsip.conf"].contains("match=127.0.0.1:5070\n"));
    config.ari_password = "secret\n[anonymous]";
    assert!(render(&config).is_err());
}
