use serde_json::json;
use std::time::Duration;
use xtask::sip_fixture::{OUTSIDE, answering, check_client_report, check_connected, scenario};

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
fn a_registration_outlasts_the_telephone_that_waits_for_a_call() {
    let registration = scenario("fxo", true, true, true, "password", Duration::ZERO);
    assert!(registration.contains("\nExpires: 600\n"));
}

#[test]
fn each_phone_dials_the_number_that_its_route_expects() {
    for (user, number) in [("fxo", "home"), ("handset", OUTSIDE)] {
        let call = scenario(user, false, true, true, "password", Duration::ZERO);
        assert!(
            call.contains(&format!("INVITE sip:{number}@[remote_ip]")),
            "{user}"
        );
        assert!(
            call.contains(&format!("To: <sip:{number}@[remote_ip]>")),
            "{user}"
        );
    }
}

#[test]
fn an_answering_phone_checks_the_invitation_that_it_receives() {
    let phone = answering("handset", "From: <sip:0312345678@");
    let (invitation, ringing) = phone.split_once("</recv>").unwrap();
    assert!(invitation.contains(r#"<recv request="INVITE"><action>"#));
    let check = r#"regexp="From: &lt;sip:0312345678@" search_in="msg" check_it="true""#;
    assert!(invitation.contains(check));
    assert!(ringing.contains("Contact: <sip:handset@[local_ip]:[local_port]>"));
}

#[test]
fn a_connected_call_needs_both_answered_phones_in_one_conversation() {
    let baseline = json!([
        {"id": "caller", "endpoint": "fxo", "state": "Up", "bridge_id": "call"},
        {"id": "phone", "endpoint": "201", "state": "Up", "bridge_id": "call"}
    ]);
    check_connected(&baseline, ["fxo", "201"]).unwrap();
    check_connected(&json!([baseline[1], baseline[0]]), ["fxo", "201"]).unwrap();
    assert!(check_connected(&baseline, ["fxo", "202"]).is_err());
    for (pointer, changed) in [
        ("/0/endpoint", json!("202")),
        ("/0/state", json!("Ring")),
        ("/0/bridge_id", json!("other")),
        ("/1/endpoint", json!("fxo")),
        ("/1/state", json!("Ringing")),
        ("/1/bridge_id", json!(null)),
    ] {
        let mut value = baseline.clone();
        *value.pointer_mut(pointer).unwrap() = changed;
        assert!(
            check_connected(&value, ["fxo", "201"]).is_err(),
            "{pointer}"
        );
    }
    let unbridged = json!([
        {"id": "caller", "endpoint": "fxo", "state": "Up"},
        {"id": "phone", "endpoint": "201", "state": "Up"}
    ]);
    for value in [
        unbridged,
        json!([]),
        json!(null),
        json!([baseline[0]]),
        json!([baseline[0], baseline[1], baseline[1]]),
    ] {
        assert!(check_connected(&value, ["fxo", "201"]).is_err(), "{value}");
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
