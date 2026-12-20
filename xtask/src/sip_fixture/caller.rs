use std::time::Duration;
use uuid::Uuid;

const HOME: &str = "sip:home@[remote_ip]:[remote_port]";
const OFFER: &str = "Content-Type: application/sdp\nContent-Length: [len]\n\nv=0\no=line 1 1 IN IP4 [local_ip]\ns=line\nc=IN IP4 [media_ip]\nt=0 0\nm=audio [rtpstream_audio_port] RTP/AVP 0 101\na=rtpmap:0 PCMU/8000\na=rtpmap:101 telephone-event/8000\na=fmtp:101 0-15\n";
const EMPTY: &str = "Content-Length: 0\n\n";

/// A call from the simulated telephone line to the home.
pub struct LabCall {
    number: String,
    patience: Duration,
    talk: Duration,
    identity: Uuid,
}

/// One request of the caller, whose branch names the transaction.
struct Request<'a> {
    method: &'a str,
    target: &'a str,
    sequence: u8,
    branch: &'a str,
    tagged: bool,
    content: &'a str,
}

impl LabCall {
    /// Describes a caller who waits for an answer and then talks for the given times.
    pub fn new(number: &str, patience: Duration, talk: Duration) -> anyhow::Result<Self> {
        Ok(Self {
            number: number.to_owned(),
            patience,
            talk,
            identity: Uuid::new_v4(),
        })
    }

    fn request(&self, request: &Request<'_>) -> String {
        let Request {
            method,
            target,
            sequence,
            branch,
            tagged,
            content,
        } = request;
        // UDP needs a retransmission of every request except ACK.
        let retransmission = if *method == "ACK" {
            ""
        } else {
            " retrans=\"500\""
        };
        let tag = if *tagged { "[peer_tag_param]" } else { "" };
        format!(
            "<send{retransmission}><![CDATA[\n{method} {target} SIP/2.0\nVia: SIP/2.0/UDP [local_ip]:[local_port];branch=z9hG4bK-{identity}-{branch}\nFrom: <sip:{number}@[remote_ip]>;tag={identity}\nTo: <sip:home@[remote_ip]>{tag}\nCall-ID: [call_id]\nCSeq: {sequence} {method}\nContact: <sip:fxo@[local_ip]:[local_port]>\nMax-Forwards: 70\n{content}]]></send>\n",
            identity = self.identity.simple(),
            number = self.number,
        )
    }

    pub fn scenario(&self, password: &str) -> String {
        let _ = (self.patience, self.talk);
        let invitation = |sequence, branch, content| {
            self.request(&Request {
                method: "INVITE",
                target: HOME,
                sequence,
                branch,
                tagged: false,
                content,
            })
        };
        let steps = [
            invitation(1, "1", OFFER),
            "<recv response=\"401\" auth=\"true\"/>\n".to_owned(),
            self.request(&Request {
                method: "ACK",
                target: HOME,
                sequence: 1,
                branch: "1",
                tagged: true,
                content: EMPTY,
            }),
            invitation(
                2,
                "2",
                &format!("[authentication username=fxo password={password}]\n{OFFER}"),
            ),
        ];
        format!(
            "<?xml version=\"1.0\"?><scenario name=\"Telephone line\">\n{}</scenario>\n",
            steps.concat()
        )
    }
}
