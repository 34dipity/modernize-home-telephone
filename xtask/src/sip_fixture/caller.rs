use std::time::Duration;
use uuid::Uuid;

const HOME: &str = "sip:home@[remote_ip]:[remote_port]";
const PEER: &str = "[$target]";
const OFFER: &str = "Content-Type: application/sdp\nContent-Length: [len]\n\nv=0\no=line 1 1 IN IP4 [local_ip]\ns=line\nc=IN IP4 [media_ip]\nt=0 0\nm=audio [rtpstream_audio_port] RTP/AVP 0 101\na=rtpmap:0 PCMU/8000\na=rtpmap:101 telephone-event/8000\na=fmtp:101 0-15\n";
const EMPTY: &str = "Content-Length: 0\n\n";
const ACCEPT_HANGUP: &str = "<send next=\"done\"><![CDATA[\nSIP/2.0 200 OK\n[last_Via:]\n[last_From:]\n[last_To:]\n[last_Call-ID:]\n[last_CSeq:]\nContent-Length: 0\n\n]]></send>\n";
// The home stores this name for a call without a number.
const WITHHELD: &str = "anonymous";
// Rusterisk refuses a call with one of these statuses, and a cancellation ends with 487.
const REFUSALS: [u16; 7] = [403, 404, 480, 486, 487, 503, 603];

/// A call from the simulated telephone line to the home.
pub struct LabCall {
    number: String,
    patience: Duration,
    talk: Duration,
    identity: Uuid,
}

impl LabCall {
    /// Describes a caller who waits for an answer and then talks for the given times.
    pub fn new(number: &str, patience: Duration, talk: Duration) -> anyhow::Result<Self> {
        anyhow::ensure!(
            number == WITHHELD || phone_core::DialNumber::parse(number.as_bytes()).is_ok(),
            "a telephone line reports a number or {WITHHELD}"
        );
        Ok(Self {
            number: number.to_owned(),
            patience,
            talk,
            identity: Uuid::new_v4(),
        })
    }

    fn request(
        &self,
        method: &str,
        target: &str,
        sequence: u8,
        branch: &str,
        content: &str,
    ) -> String {
        // UDP needs a retransmission of every request except ACK.
        let retransmission = if method == "ACK" {
            ""
        } else {
            " retrans=\"500\""
        };
        let tag = if matches!(method, "ACK" | "BYE") {
            "[peer_tag_param]"
        } else {
            ""
        };
        format!(
            "<send{retransmission}><![CDATA[\n{method} {target} SIP/2.0\nVia: SIP/2.0/UDP [local_ip]:[local_port];branch=z9hG4bK-{identity}-{branch}\nFrom: <sip:{number}@[remote_ip]>;tag={identity}\nTo: <sip:home@[remote_ip]>{tag}\nCall-ID: [call_id]\nCSeq: {sequence} {method}\nContact: <sip:fxo@[local_ip]:[local_port]>\nMax-Forwards: 70\n{content}]]></send>\n",
            identity = self.identity.simple(),
            number = self.number,
        )
    }

    /// The longest time that the call can last.
    pub fn longest(&self) -> Duration {
        self.patience + self.talk
    }

    pub fn scenario(&self, password: &str) -> String {
        let authenticated = format!("[authentication username=fxo password={password}]\n{OFFER}");
        // SIPp takes the action after a timeout from the first message that it expects.
        let patience = format!(
            " timeout=\"{}\" ontimeout=\"abandon\"",
            milliseconds(self.patience)
        );
        // A response that advances the scenario starts another timeout.
        let progress = [100, 180]
            .map(|status| format!("<recv response=\"{status}\" optional=\"true\" advance_state=\"false\"{patience}/>\n"))
            .concat();
        let refusals = REFUSALS
            .map(|status| {
                format!(
                    "<recv response=\"{status}\" optional=\"true\" next=\"refused\"{patience}/>\n"
                )
            })
            .concat();
        let steps = [
            self.request("INVITE", HOME, 1, "1", OFFER),
            "<recv response=\"401\" auth=\"true\"/>\n".to_owned(),
            self.request("ACK", HOME, 1, "1", EMPTY),
            self.request("INVITE", HOME, 2, "2", &authenticated),
            progress,
            refusals,
            super::authentication::answer(&patience),
            self.request("ACK", PEER, 2, "2-answered", EMPTY),
            "<nop><action><exec rtp_stream=\"/artifacts/caller.ulaw,-1,0\"/></action></nop>\n"
                .to_owned(),
            format!(
                "<recv request=\"BYE\" timeout=\"{}\" ontimeout=\"leave\"/>\n",
                milliseconds(self.talk)
            ),
            ACCEPT_HANGUP.to_owned(),
            "<label id=\"leave\"/>\n".to_owned(),
            self.request("BYE", PEER, 3, "3", EMPTY),
            "<recv response=\"200\" next=\"done\"/>\n".to_owned(),
            "<label id=\"abandon\"/>\n".to_owned(),
            self.request("CANCEL", HOME, 2, "2", EMPTY),
            "<recv response=\"200\"/>\n<recv response=\"487\"/>\n".to_owned(),
            "<label id=\"refused\"/>\n".to_owned(),
            self.request("ACK", HOME, 2, "2", EMPTY),
            "<label id=\"done\"/>\n".to_owned(),
        ];
        format!(
            "<?xml version=\"1.0\"?><scenario name=\"Telephone line\">\n{}</scenario>\n",
            steps.concat()
        )
    }
}

/// SIPp waits without a limit for a timeout of zero.
fn milliseconds(limit: Duration) -> u128 {
    limit.as_millis().max(1)
}
