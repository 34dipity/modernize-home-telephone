use serde_json::json;
use std::{collections::BTreeMap, time::Duration};
use xtask::sip_fixture::{
    check_channel, check_client_report, check_connected, held_settings, scenario, shipped_settings,
};

#[test]
fn a_call_sends_its_later_requests_to_the_received_contact() {
    let call = scenario("fxo", false, true, true, "password", Duration::from_secs(1));
    let (dialed, answered) = call.split_once("<recv response=\"200\"").unwrap();
    assert!(!dialed.contains("[$target]"));
    let redirect = answered
        .find("<setdest host=\"[$host]\" port=\"[$port]\" protocol=\"udp\"/>")
        .unwrap();
    for method in ["ACK", "BYE"] {
        let request = answered
            .find(&format!("{method} [$target] SIP/2.0"))
            .unwrap();
        assert!(redirect < request, "{method}");
    }
    assert!(!answered.contains("[remote_port] SIP/2.0"));
}

#[test]
fn the_call_fixture_changes_only_the_lines_that_need_the_telephone_server() {
    let shipped = shipped_settings().unwrap();
    let held = held_settings().unwrap();
    assert!(shipped["pjsip.conf"].contains("bind=192.0.2.10:5060\n"));
    assert_eq!(
        shipped.keys().collect::<Vec<_>>(),
        held.keys().collect::<Vec<_>>()
    );
    for (name, body) in &shipped {
        if name != "extensions.conf" {
            assert_eq!(&held[name], body, "{name}");
        }
    }
    let dialplan = |settings: &BTreeMap<String, String>| {
        settings["extensions.conf"]
            .replace("Stasis(homephone,inbound)", "HELD")
            .replace("Stasis(homephone,outbound,${EXTEN})", "HELD")
            .replace("Answer()\n same => n,Wait(10)", "HELD")
    };
    assert_ne!(shipped["extensions.conf"], held["extensions.conf"]);
    assert_eq!(dialplan(&shipped), dialplan(&held));
}

#[test]
fn gateway_observations_require_the_authenticated_endpoint_context_and_original_number() {
    let baseline = json!([{
        "name": "PJSIP/fxo-00000001",
        "caller": {"number": "0312345678"},
        "dialplan": {"context": "home-carrier"}
    }]);
    check_channel(&baseline, "fxo", "home-carrier").unwrap();
    for (pointer, changed) in [
        ("/0/name", "PJSIP/handset-00000001"),
        ("/0/name", "PJSIP/fxo-spoof-00000001"),
        ("/0/caller/number", "fxo"),
        ("/0/dialplan/context", "home-outbound"),
    ] {
        let mut value = baseline.clone();
        *value.pointer_mut(pointer).unwrap() = changed.into();
        assert!(check_channel(&value, "fxo", "home-carrier").is_err());
    }
    for value in [json!([]), json!(null), json!([baseline[0], baseline[0]])] {
        assert!(check_channel(&value, "fxo", "home-carrier").is_err());
    }
}

#[test]
fn a_connected_call_needs_both_answered_phones_and_the_original_number() {
    let baseline = json!([
        {
            "name": "PJSIP/fxo-00000001",
            "state": "Up",
            "caller": {"number": "0312345678"},
            "dialplan": {"context": "home-carrier"}
        },
        {"name": "PJSIP/handset-00000002", "state": "Up"}
    ]);
    check_connected(&baseline).unwrap();
    let reversed = json!([baseline[1], baseline[0]]);
    check_connected(&reversed).unwrap();
    for (pointer, changed) in [
        ("/0/name", "PJSIP/browser-00000001"),
        ("/0/state", "Ring"),
        ("/0/caller/number", "fxo"),
        ("/0/dialplan/context", "home-outbound"),
        ("/1/name", "PJSIP/fxo-00000002"),
        ("/1/state", "Ringing"),
    ] {
        let mut value = baseline.clone();
        *value.pointer_mut(pointer).unwrap() = changed.into();
        assert!(check_connected(&value).is_err(), "{pointer}");
    }
    for value in [
        json!([]),
        json!(null),
        json!([baseline[0]]),
        json!([baseline[1]]),
        json!([baseline[0], baseline[1], baseline[1]]),
    ] {
        assert!(check_connected(&value).is_err(), "{value}");
    }
}

#[test]
fn sip_client_reports_require_one_completed_dialog_without_failure() {
    let header = "IncomingCall(C);OutgoingCall(C);SuccessfulCall(C);FailedCall(C);CurrentCall\n";
    check_client_report(&format!("{header}0;1;1;0;0\n")).unwrap();
    for values in [
        "1;0;1;0;0",
        "0;0;0;0;0",
        "0;1;0;1;0",
        "0;1;1;0;1",
        "0;2;2;0;0",
        "0;1;1;0",
    ] {
        assert!(check_client_report(&format!("{header}{values}\n")).is_err());
    }
}
