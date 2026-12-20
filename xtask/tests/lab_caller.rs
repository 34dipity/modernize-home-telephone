use std::time::Duration;
use xtask::sip_fixture::{HANDSET_RINGING, LabCall};

fn call(number: &str) -> anyhow::Result<LabCall> {
    LabCall::new(number, Duration::from_secs(2), Duration::from_secs(5))
}

#[test]
fn a_lab_call_comes_from_the_telephone_line_with_the_callers_number() {
    let scenario = call("0312345678").unwrap().scenario("line-password");
    let invitations: Vec<_> = scenario
        .split("<send")
        .filter(|step| step.contains("\nINVITE sip:home@[remote_ip]:[remote_port] SIP/2.0\n"))
        .collect();
    assert_eq!(invitations.len(), 2);
    for invitation in &invitations {
        assert!(invitation.contains("\nFrom: <sip:0312345678@[remote_ip]>;tag="));
        assert!(invitation.contains("\na=rtpmap:101 telephone-event/8000\n"));
    }
    assert!(!invitations[0].contains("[authentication "));
    assert!(invitations[1].contains("\n[authentication username=fxo password=line-password]\n"));
}

#[test]
fn a_lab_call_needs_a_number_that_a_telephone_line_can_report() {
    for number in ["0312345678", "+81312345678", "9", "anonymous"] {
        assert!(call(number).is_ok(), "{number}");
    }
    for number in ["", "+", "03-1234", "0312345678\n", "a]]>", &"1".repeat(33)] {
        assert!(call(number).is_err(), "{number:?}");
    }
}

#[test]
fn a_caller_without_time_still_leaves() {
    // SIPp waits without a limit for a timeout of zero.
    let hurried = LabCall::new("1", Duration::ZERO, Duration::ZERO).unwrap();
    let scenario = hurried.scenario("line-password");
    assert!(!scenario.contains("timeout=\"0\""));
    for step in ["abandon", "leave"] {
        assert!(scenario.contains(&format!("timeout=\"1\" ontimeout=\"{step}\"")));
    }
}

#[test]
fn two_lab_calls_never_share_a_dialog() {
    let identity = |scenario: &str| {
        let (_, tail) = scenario.split_once(">;tag=").unwrap();
        tail.lines().next().unwrap().to_owned()
    };
    let [first, second] = [(); 2].map(|()| call("1").unwrap().scenario("line-password"));
    assert_ne!(identity(&first), identity(&second));
    assert!(first.contains(&format!("branch=z9hG4bK-{}-1\n", identity(&first))));
}

fn answered(scenario: &str) -> &str {
    let (_, answered) = scenario
        .split_once("<recv response=\"200\" timeout=\"2000\"")
        .unwrap();
    answered.split_once("<label id=\"abandon\"/>").unwrap().0
}

#[test]
fn an_answered_caller_plays_a_tone_and_hangs_up_after_the_talk() {
    let scenario = call("0312345678").unwrap().scenario("line-password");
    let answered = answered(&scenario);
    let position = |step: &str| answered.find(step).unwrap_or_else(|| panic!("{step}"));
    let order = [
        "<setdest host=\"[$host]\" port=\"[$port]\" protocol=\"udp\"/>",
        "\nACK [$target] SIP/2.0\n",
        "rtp_stream=\"/artifacts/caller.ulaw,-1,0\"",
        "<recv request=\"BYE\" timeout=\"5000\" ontimeout=\"leave\"/>",
        "<label id=\"leave\"/>",
        "\nBYE [$target] SIP/2.0\n",
    ]
    .map(position);
    assert!(order.is_sorted(), "{order:?}");
}

#[test]
fn a_caller_who_gives_up_cancels_the_ringing_invitation() {
    let scenario = call("0312345678").unwrap().scenario("line-password");
    let (_, waiting) = scenario.rsplit_once("[authentication ").unwrap();
    let (waiting, _) = waiting.split_once("<label id=\"abandon\"/>").unwrap();
    // SIPp takes the action after a timeout from the first message that it expects.
    for response in waiting.split("<recv response=").skip(1) {
        let (expected, _) = response.split_once(">").unwrap();
        if !expected.starts_with("\"200\" next") {
            assert!(
                expected.contains(" timeout=\"2000\" ontimeout=\"abandon\""),
                "{expected}"
            );
        }
    }
    let (_, abandoned) = scenario.split_once("<label id=\"abandon\"/>").unwrap();
    let branch = |step: &str| {
        let (_, tail) = step.split_once(";branch=").unwrap();
        tail.lines().next().unwrap().to_owned()
    };
    let (dialed, _) = scenario.split_once("\nCSeq: 2 INVITE\n").unwrap();
    let invitation = &dialed[dialed.rfind("\nINVITE ").unwrap()..];
    let cancellation = &abandoned[abandoned.find("\nCANCEL sip:home@").unwrap()..];
    assert_eq!(branch(cancellation), branch(invitation));
    assert!(cancellation.contains("\nCSeq: 2 CANCEL\n"));
    let (_, ended) = cancellation
        .split_once("<recv response=\"200\"/>\n<recv response=\"487\"/>\n")
        .unwrap();
    assert!(ended.contains("\nACK sip:home@"));
}

#[test]
fn a_late_ringing_response_never_extends_the_patience() {
    let scenario = call("0312345678").unwrap().scenario("line-password");
    // SIPp starts another timeout whenever a response advances the scenario.
    for status in [100, 180] {
        let step =
            format!("<recv response=\"{status}\" optional=\"true\" advance_state=\"false\" ");
        assert!(scenario.contains(&step), "{status}");
    }
}

#[test]
fn a_caller_accepts_each_refusal_of_the_home() {
    let scenario = call("0312345678").unwrap().scenario("line-password");
    for status in [403, 404, 480, 486, 487, 503, 603] {
        assert!(
            scenario.contains(&format!(
                "<recv response=\"{status}\" optional=\"true\" next=\"refused\" "
            )),
            "{status}"
        );
    }
    let (_, refused) = scenario.split_once("<label id=\"refused\"/>").unwrap();
    assert!(refused.contains("\nACK sip:home@"));
}

#[test]
fn a_ringing_handset_expects_the_cancellation_of_the_caller() {
    let order = [
        "<recv request=\"INVITE\"/>",
        "SIP/2.0 180 Ringing",
        "<recv request=\"CANCEL\" timeout=\"20000\"/>",
        "SIP/2.0 200 OK",
        "SIP/2.0 487 Request Terminated",
        "CSeq: [last_cseq_number] INVITE",
        "<recv request=\"ACK\"/>",
    ]
    .map(|step| {
        HANDSET_RINGING
            .find(step)
            .unwrap_or_else(|| panic!("{step}"))
    });
    assert!(order.is_sorted(), "{order:?}");
    assert!(!HANDSET_RINGING.contains("m=audio"));
}
