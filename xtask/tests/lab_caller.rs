use std::time::Duration;
use xtask::sip_fixture::LabCall;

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
