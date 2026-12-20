use super::network::{self, ADAPTER, GATEWAY, HANDSET, PrivateNetwork};
use anyhow::{Context, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PASSWORD: &str = "gatewayAuthenticationFixture";
pub(super) const ARI_PASSWORD: &str = "ariAuthenticationFixture";
const CALLER: &str = "0312345678";
// The gateway ends an answered call when no ACK arrives within 64 times the first retransmission delay.
const ACKNOWLEDGMENT_WAIT: Duration = Duration::from_secs(32);
const TALK: Duration = Duration::from_secs(35);
pub(super) const HANDSET_ANSWER: &str = r#"<?xml version="1.0"?><scenario name="Handset answer">
<recv request="INVITE"/>
<send><![CDATA[
SIP/2.0 180 Ringing
[last_Via:]
[last_From:]
[last_To:];tag=handset[call_number]
[last_Call-ID:]
[last_CSeq:]
Contact: <sip:handset@[local_ip]:[local_port]>
Content-Length: 0

]]></send>
<pause milliseconds="500"/>
<send retrans="500"><![CDATA[
SIP/2.0 200 OK
[last_Via:]
[last_From:]
[last_To:];tag=handset[call_number]
[last_Call-ID:]
[last_CSeq:]
Contact: <sip:handset@[local_ip]:[local_port]>
Content-Type: application/sdp
Content-Length: [len]

v=0
o=fixture 1 1 IN IP4 [local_ip]
s=fixture
c=IN IP4 [media_ip]
t=0 0
m=audio [media_port] RTP/AVP 0
a=rtpmap:0 PCMU/8000
]]></send>
<recv request="ACK"/>
<recv request="BYE" timeout="60000"/>
<send><![CDATA[
SIP/2.0 200 OK
[last_Via:]
[last_From:]
[last_To:]
[last_Call-ID:]
[last_CSeq:]
Content-Length: 0

]]></send>
</scenario>
"#;
/// A handset that nobody answers, which stops ringing after the caller leaves.
pub const HANDSET_RINGING: &str = r#"<?xml version="1.0"?><scenario name="Handset ringing">
<recv request="INVITE"/>
<send><![CDATA[
SIP/2.0 180 Ringing
[last_Via:]
[last_From:]
[last_To:];tag=handset[call_number]
[last_Call-ID:]
[last_CSeq:]
Contact: <sip:handset@[local_ip]:[local_port]>
Content-Length: 0

]]></send>
<recv request="CANCEL" timeout="20000"/>
<send><![CDATA[
SIP/2.0 200 OK
[last_Via:]
[last_From:]
[last_To:];tag=handset[call_number]
[last_Call-ID:]
[last_CSeq:]
Content-Length: 0

]]></send>
<send retrans="500"><![CDATA[
SIP/2.0 487 Request Terminated
[last_Via:]
[last_From:]
[last_To:];tag=handset[call_number]
[last_Call-ID:]
CSeq: [last_cseq_number] INVITE
Content-Length: 0

]]></send>
<recv request="ACK"/>
</scenario>
"#;
/// Receives an answer and sends the later ACK and BYE to its Contact, as a telephone does.
pub(super) fn answer(attributes: &str) -> String {
    format!(
        r#"<recv response="200"{attributes}><action>
<ereg regexp="sip:([^@]*@)?([^:;&gt;]+):([0-9]+)" search_in="hdr" header="Contact:" check_it="true" assign_to="target,user,host,port"/>
<setdest host="[$host]" port="[$port]" protocol="udp"/>
</action></recv>
<Reference variables="user"/>
"#
    )
}

pub fn check_channel(
    value: &serde_json::Value,
    endpoint: &str,
    context: &str,
) -> anyhow::Result<()> {
    let channels = value.as_array().context("missing ARI channel inventory")?;
    ensure!(
        channels.len() == 1,
        "expected exactly one authenticated SIP channel"
    );
    ensure!(
        admitted(&channels[0], endpoint, context),
        "SIP authentication changed the endpoint, context, or caller number"
    );
    Ok(())
}

/// Accepts only a call from the telephone line that the handset answered.
pub fn check_connected(value: &serde_json::Value) -> anyhow::Result<()> {
    let channels = value.as_array().context("missing ARI channel inventory")?;
    let count = |matches: &dyn Fn(&serde_json::Value) -> bool| {
        channels
            .iter()
            .filter(|channel| channel["state"] == "Up" && matches(channel))
            .count()
    };
    ensure!(
        channels.len() == 2
            && count(&|channel| admitted(channel, "fxo", "home-carrier")) == 1
            && count(&|channel| names(channel, "handset")) == 1,
        "the telephone line and the handset are not connected"
    );
    Ok(())
}

fn names(channel: &serde_json::Value, endpoint: &str) -> bool {
    channel["name"]
        .as_str()
        .and_then(|name| name.strip_prefix(&format!("PJSIP/{endpoint}-")))
        .is_some_and(|suffix| {
            suffix.len() == 8 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

fn admitted(channel: &serde_json::Value, endpoint: &str, context: &str) -> bool {
    names(channel, endpoint)
        && channel["dialplan"]["context"] == context
        && channel["caller"]["number"] == CALLER
}

fn message(
    method: &str,
    sequence: u8,
    answered: bool,
    user: &str,
    password: &str,
    authenticated: bool,
    body: bool,
) -> String {
    let from = if method == "REGISTER" { user } else { CALLER };
    let (uri, branch) = match (method, answered) {
        // An ACK for an answer starts its own transaction, and each later request goes to Contact.
        (_, true) => ("[$target]", format!("{sequence}-answered")),
        ("REGISTER", false) => ("sip:[remote_ip]:[remote_port]", sequence.to_string()),
        (_, false) => ("sip:1@[remote_ip]:[remote_port]", sequence.to_string()),
    };
    let to = if method == "REGISTER" { user } else { "1" };
    let tag = if matches!(method, "ACK" | "BYE") {
        "[peer_tag_param]"
    } else {
        ""
    };
    let retransmit = if method == "ACK" {
        ""
    } else {
        " retrans=\"500\""
    };
    let auth = if authenticated {
        format!("[authentication username={user} password={password}]\n")
    } else {
        String::new()
    };
    let content = if body {
        "Content-Type: application/sdp\nContent-Length: [len]\n\nv=0\no=fixture 1 1 IN IP4 [local_ip]\ns=fixture\nc=IN IP4 [media_ip]\nt=0 0\nm=audio [media_port] RTP/AVP 0\na=rtpmap:0 PCMU/8000\n"
    } else {
        "Content-Length: 0\n\n"
    };
    format!(
        "<send{retransmit}><![CDATA[\n{method} {uri} SIP/2.0\nVia: SIP/2.0/UDP [local_ip]:[local_port];branch=z9hG4bK-[call_number]-{branch}\nFrom: <sip:{from}@[remote_ip]>;tag=[call_number]\nTo: <sip:{to}@[remote_ip]>{tag}\nCall-ID: [call_id]\nCSeq: {sequence} {method}\nContact: <sip:{user}@[local_ip]:[local_port]>\nMax-Forwards: 70\nExpires: 60\n{auth}{content}]]></send>\n"
    )
}

pub fn scenario(
    user: &str,
    register: bool,
    allowed: bool,
    authenticate: bool,
    password: &str,
    talk: Duration,
) -> String {
    let method = if register { "REGISTER" } else { "INVITE" };
    let mut steps = message(method, 1, false, user, password, false, !register);
    steps += "<recv response=\"401\" auth=\"true\"/>\n";
    if !register {
        steps += &message("ACK", 1, false, user, password, false, false);
    }
    if authenticate {
        steps += &message(method, 2, false, user, password, true, !register);
        if allowed {
            if !register {
                steps += "<recv response=\"100\" optional=\"true\"/>\n<recv response=\"180\" optional=\"true\"/>\n";
            }
            if register {
                steps += "<recv response=\"200\"/>\n";
            } else {
                steps += &answer("");
                steps += &message("ACK", 2, true, user, password, false, false);
                steps += &format!("<pause milliseconds=\"{}\"/>\n", talk.as_millis());
                steps += &message("BYE", 3, true, user, password, false, false);
                steps += "<recv response=\"200\"/>\n";
            }
        } else {
            steps += "<recv response=\"401\"/>\n";
            steps += &message("ACK", 2, false, user, password, false, false);
        }
    }
    format!(
        "<?xml version=\"1.0\"?><scenario name=\"Gateway authentication\">\n{steps}</scenario>\n"
    )
}

/// The settings of an installation, with credentials that only the fixture uses.
pub fn shipped_settings() -> anyhow::Result<BTreeMap<String, String>> {
    crate::rusterisk::render(&crate::rusterisk::Configuration {
        address: GATEWAY.parse()?,
        ari_password: ARI_PASSWORD,
        browser_password: PASSWORD,
        gateway_password: PASSWORD,
        lab: false,
    })
}

/// Holds each call in the gateway, because the fixture runs without the telephone server.
pub fn held_settings() -> anyhow::Result<BTreeMap<String, String>> {
    let mut settings = shipped_settings()?;
    let dialplan = settings
        .get_mut("extensions.conf")
        .context("missing dialplan")?;
    *dialplan = dialplan
        .replace("Stasis(homephone,inbound)", "Answer()\n same => n,Wait(10)")
        .replace(
            "Stasis(homephone,outbound,${EXTEN})",
            "Answer()\n same => n,Wait(10)",
        );
    Ok(settings)
}

pub fn run(directory: &Path, gateway: &crate::manager::Image) -> anyhow::Result<Vec<PathBuf>> {
    let gateway_image = crate::manager::verified_image_id(gateway)?;
    let directory = directory.join("gateway-authentication");
    crate::operations::initialize(
        &directory,
        "127.0.0.1".parse()?,
        "http://localhost:8787".into(),
        true,
    )?;
    let network = PrivateNetwork::create(&directory)?;
    let mut artifacts = authenticate(&network, &directory, &gateway_image)?;
    artifacts.extend(connect(&network, &directory, &gateway_image)?);
    network.remove()?;
    Ok(artifacts)
}

/// Calls the handset from the telephone line with every shipped setting, including the dialplan.
fn connect(
    network: &PrivateNetwork,
    directory: &Path,
    image: &str,
) -> anyhow::Result<Vec<PathBuf>> {
    let target = format!("{GATEWAY}:5060");
    let gateway = network.gateway(image, &shipped_settings()?)?;
    let mut artifacts = vec![];
    for (name, user, address) in [
        ("line-ready", "fxo", ADAPTER),
        ("handset-ready", "handset", HANDSET),
    ] {
        let registered = network
            .client(
                name,
                address,
                &[&target, "-auth_uri", &target],
                &scenario(user, true, true, true, PASSWORD, Duration::ZERO),
                Duration::from_secs(8),
            )?
            .finish(|| Ok(()))?;
        super::check_client_report(&network::counters(&registered)?)?;
        artifacts.extend(registered);
    }
    let limit = TALK + Duration::from_secs(10);
    let handset = network.client("connected-handset", HANDSET, &[], HANDSET_ANSWER, limit)?;
    handset.await_listening()?;
    let line = network.client(
        "connected-line",
        ADAPTER,
        &[&target, "-auth_uri", &format!("1@{target}")],
        &scenario("fxo", false, true, true, PASSWORD, TALK),
        limit,
    )?;
    let mut connected: Option<(Instant, Instant)> = None;
    let line = line.finish(|| {
        if let Ok(value) = gateway.channels()
            && check_connected(&value).is_ok()
        {
            let now = Instant::now();
            if let Some((_, last)) = &mut connected {
                *last = now;
            } else {
                let snapshot = directory.join("connected-channels.txt");
                crate::operations::private_file(
                    &snapshot,
                    serde_json::to_string(&value)?.as_bytes(),
                )?;
                artifacts.push(snapshot);
                connected = Some((now, now));
            }
        }
        Ok(())
    })?;
    let handset = handset.finish(|| Ok(()))?;
    super::check_client_report(&network::counters(&line)?)?;
    super::check_report(&network::counters(&handset)?)?;
    ensure!(
        connected.is_some_and(|(first, last)| last - first > ACKNOWLEDGMENT_WAIT),
        "the call ended while the gateway could still wait for an acknowledgment"
    );
    gateway.await_empty()?;
    artifacts.extend(line);
    artifacts.extend(handset);
    gateway.remove()?;
    Ok(artifacts)
}

fn authenticate(
    network: &PrivateNetwork,
    directory: &Path,
    image: &str,
) -> anyhow::Result<Vec<PathBuf>> {
    let gateway = network.gateway(image, &held_settings()?)?;
    let mut artifacts = vec![];
    for (name, user, register, allowed, authenticate, password, context) in [
        (
            "fxo-register",
            "fxo",
            true,
            true,
            true,
            PASSWORD,
            "home-carrier",
        ),
        (
            "handset-register",
            "handset",
            true,
            true,
            true,
            PASSWORD,
            "home-outbound",
        ),
        (
            "fxo-caller",
            "fxo",
            false,
            true,
            true,
            PASSWORD,
            "home-carrier",
        ),
        (
            "handset-caller",
            "handset",
            false,
            true,
            true,
            PASSWORD,
            "home-outbound",
        ),
        (
            "wrong-password",
            "fxo",
            false,
            false,
            true,
            "wrongFixtureCredential",
            "",
        ),
        (
            "unknown-caller",
            "unknown",
            false,
            false,
            true,
            PASSWORD,
            "",
        ),
        ("unauthenticated", "fxo", false, false, false, PASSWORD, ""),
    ] {
        let target = format!("{GATEWAY}:5060");
        let requested = if register {
            target.clone()
        } else {
            format!("1@{target}")
        };
        let client = network.client(
            name,
            if user == "handset" { HANDSET } else { ADAPTER },
            &[&target, "-auth_uri", &requested],
            &scenario(
                user,
                register,
                allowed,
                authenticate,
                password,
                Duration::from_secs(1),
            ),
            Duration::from_secs(8),
        )?;
        let mut observed = register || !allowed;
        let finished = client
            .finish(|| {
                if !observed
                    && let Ok(value) = gateway.channels()
                    && check_channel(&value, user, context).is_ok()
                {
                    let snapshot = directory.join(format!("{name}-channel.txt"));
                    crate::operations::private_file(
                        &snapshot,
                        serde_json::to_string(&value)?.as_bytes(),
                    )?;
                    artifacts.push(snapshot);
                    observed = true;
                }
                Ok(())
            })
            .with_context(|| format!("SIP authentication case {name}"))?;
        ensure!(
            observed,
            "SIP authentication case {name} has no matching ARI observation"
        );
        super::check_client_report(&network::counters(&finished)?)?;
        gateway.await_empty()?;
        artifacts.extend(finished);
    }
    gateway.remove()?;
    Ok(artifacts)
}
