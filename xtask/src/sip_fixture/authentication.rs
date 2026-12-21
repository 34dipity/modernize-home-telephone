use super::network::{self, ADAPTER, Client, GATEWAY, HANDSET, PrivateNetwork};
use anyhow::{Context, ensure};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PASSWORD: &str = "gatewayAuthenticationFixture";
pub(super) const ARI_PASSWORD: &str = "ariAuthenticationFixture";
const CALLER: &str = "0312345678";
// The gateway gives up an unanswered message after 64 times the first retransmission delay.
const ACKNOWLEDGMENT_WAIT: Duration = Duration::from_secs(32);
const TALK: Duration = Duration::from_secs(35);
const HANGUP: Duration = Duration::from_secs(2);
/// The number that the handset dials on the telephone line.
pub const OUTSIDE: &str = "0398765432";
// A route of the installation names the calls from the telephone line.
const HOME: &str = "home";
const ANSWERING: &str = r#"<?xml version="1.0"?><scenario name="Answering phone">
<recv request="INVITE"><action>
<ereg regexp="EXPECTED" search_in="msg" check_it="true" assign_to="invitation"/>
</action></recv>
<Reference variables="invitation"/>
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
/// A phone that answers the invitation that its message has to match.
pub fn answering(user: &str, expected: &str) -> String {
    ANSWERING
        .replace("EXPECTED", &expected.replace('<', "&lt;"))
        .replace("<sip:handset@", &format!("<sip:{user}@"))
}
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

/// Accepts only two answered phones that hear each other.
pub fn check_connected(value: &serde_json::Value, endpoints: [&str; 2]) -> anyhow::Result<()> {
    let channels = value.as_array().context("missing channel inventory")?;
    let connected = |endpoint: &str| {
        channels
            .iter()
            .filter(|channel| channel["endpoint"] == endpoint && channel["state"] == "Up")
            .count()
            == 1
    };
    ensure!(
        channels.len() == 2
            && endpoints.into_iter().all(connected)
            && channels[0]["bridge_id"].is_string()
            && channels[0]["bridge_id"] == channels[1]["bridge_id"],
        "the two phones are not connected"
    );
    Ok(())
}

/// The number that a route of the installation accepts from a phone.
fn called(user: &str) -> &'static str {
    if user == "handset" { OUTSIDE } else { HOME }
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
    let dialed = format!("sip:{}@[remote_ip]:[remote_port]", called(user));
    let (uri, branch) = match (method, answered) {
        // An ACK for an answer starts its own transaction, and each later request goes to Contact.
        (_, true) => ("[$target]", format!("{sequence}-answered")),
        ("REGISTER", false) => ("sip:[remote_ip]:[remote_port]", sequence.to_string()),
        (_, false) => (dialed.as_str(), sequence.to_string()),
    };
    let to = if method == "REGISTER" {
        user
    } else {
        called(user)
    };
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
        "<send{retransmit}><![CDATA[\n{method} {uri} SIP/2.0\nVia: SIP/2.0/UDP [local_ip]:[local_port];branch=z9hG4bK-[call_id]-{branch}\nFrom: <sip:{from}@[remote_ip]>;tag=[call_number]\nTo: <sip:{to}@[remote_ip]>{tag}\nCall-ID: [call_id]\nCSeq: {sequence} {method}\nContact: <sip:{user}@[local_ip]:[local_port]>\nMax-Forwards: 70\nExpires: 600\n{auth}{content}]]></send>\n"
    )
}

/// Removes the registration of a telephone, so that no later call rings it.
pub fn departure(user: &str, password: &str) -> String {
    scenario(user, true, true, true, password, Duration::ZERO)
        .replace("\nExpires: 600\n", "\nExpires: 0\n")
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
pub(super) fn shipped_settings() -> anyhow::Result<String> {
    crate::rusterisk::call_settings(&crate::rusterisk::Configuration {
        address: GATEWAY.parse()?,
        ari_password: ARI_PASSWORD,
        browser_password: PASSWORD,
        gateway_password: PASSWORD,
        lab: false,
    })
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
    let mut artifacts = authenticate(&network, &gateway_image)?;
    artifacts.extend(connect(&network, &directory, &gateway_image)?);
    artifacts.extend(reconnect(&network, &gateway_image)?);
    network.remove()?;
    Ok(artifacts)
}

/// Runs one telephone that calls or registers with the gateway.
fn caller(
    network: &PrivateNetwork,
    name: &str,
    user: &str,
    scenario: &str,
    limit: Duration,
) -> anyhow::Result<Client> {
    let target = format!("{GATEWAY}:5060");
    let requested = if scenario.contains("REGISTER") {
        target.clone()
    } else {
        format!("{}@{target}", called(user))
    };
    let address = if user == "handset" { HANDSET } else { ADAPTER };
    let role = [target.as_str(), "-auth_uri", &requested];
    network.client(name, address, &role, scenario, limit)
}

/// Registers the telephone line and the handset, which then leave the network.
fn register(network: &PrivateNetwork, purpose: &str) -> anyhow::Result<Vec<PathBuf>> {
    let mut artifacts = vec![];
    for user in ["fxo", "handset"] {
        let name = format!("{purpose}-{user}-ready");
        let scenario = scenario(user, true, true, true, PASSWORD, Duration::ZERO);
        let registered =
            caller(network, &name, user, &scenario, Duration::from_secs(8))?.finish(|| Ok(()))?;
        super::check_client_report(&network::counters(&registered)?)?;
        artifacts.extend(registered);
    }
    Ok(artifacts)
}

/// The answering phone starts first, so its limit includes the start of the caller.
fn answering_limit(calling: Duration) -> Duration {
    calling + network::DOCKER_HANGS
}

#[cfg(test)]
#[test]
fn an_answering_phone_outlasts_a_caller_that_docker_starts_late() {
    let observed_start = Duration::from_secs(10);
    let calling = TALK + Duration::from_secs(10);
    assert!(answering_limit(calling) > observed_start + calling);
}

/// Connects two phones, and calls `observe` until both leave the call.
fn converse(
    network: &PrivateNetwork,
    purpose: &str,
    user: &str,
    talk: Duration,
    observe: impl FnMut() -> anyhow::Result<()>,
) -> anyhow::Result<Vec<PathBuf>> {
    let (answerer, address, expected) = if user == "handset" {
        ("fxo", ADAPTER, format!("INVITE sip:{OUTSIDE}@"))
    } else {
        ("handset", HANDSET, format!("From: <sip:{CALLER}@"))
    };
    let limit = talk + Duration::from_secs(10);
    let answering = answering(answerer, &expected);
    let mut answerer = network.client(
        &format!("{purpose}-answer"),
        address,
        &[],
        &answering,
        answering_limit(limit),
    )?;
    answerer.await_listening()?;
    let scenario = scenario(user, false, true, true, PASSWORD, talk);
    let caller = caller(network, &format!("{purpose}-call"), user, &scenario, limit)?;
    let caller = caller.finish(observe)?;
    let answerer = answerer.finish(|| Ok(()))?;
    super::check_client_report(&network::counters(&caller)?)?;
    super::check_report(&network::counters(&answerer)?)?;
    Ok([caller, answerer].concat())
}

/// Connects the phones in both directions with every shipped setting.
fn connect(
    network: &PrivateNetwork,
    directory: &Path,
    image: &str,
) -> anyhow::Result<Vec<PathBuf>> {
    let gateway = network.gateway(image, &shipped_settings()?)?;
    let mut artifacts = register(network, "connected")?;
    artifacts.extend(converse(
        network,
        "dialed",
        "handset",
        Duration::from_secs(1),
        || Ok(()),
    )?);
    gateway.await_empty(HANGUP)?;
    let snapshot = directory.join("connected-channels.txt");
    let mut connected: Option<(Instant, Instant)> = None;
    artifacts.extend(converse(network, "connected", "fxo", TALK, || {
        if let Ok(value) = gateway.channels()
            && check_connected(&value, ["fxo", phone_core::home::HANDSET]).is_ok()
        {
            let now = Instant::now();
            if let Some((_, last)) = &mut connected {
                *last = now;
            } else {
                crate::operations::private_file(
                    &snapshot,
                    serde_json::to_string(&value)?.as_bytes(),
                )?;
                connected = Some((now, now));
            }
        }
        Ok(())
    })?);
    ensure!(
        connected.is_some_and(|(first, last)| last - first > ACKNOWLEDGMENT_WAIT),
        "the call ended while the gateway could still wait for an acknowledgment"
    );
    artifacts.push(snapshot);
    gateway.await_empty(HANGUP)?;
    gateway.remove()?;
    Ok(artifacts)
}

/// Cuts the gateway off while it rings a handset without power, and expects the next call to work.
fn reconnect(network: &PrivateNetwork, image: &str) -> anyhow::Result<Vec<PathBuf>> {
    let gateway = network.gateway(image, &shipped_settings()?)?;
    let mut artifacts = register(network, "cut")?;
    let scenario = scenario("fxo", false, true, true, PASSWORD, Duration::ZERO);
    let waiting = caller(
        network,
        "cut-call",
        "fxo",
        &scenario,
        Duration::from_secs(30),
    )?;
    gateway.await_call()?;
    gateway.interrupt(network)?;
    waiting.abandon()?;
    // Neither phone answers again, so the gateway gives up the ringing by itself.
    gateway.await_empty(ACKNOWLEDGMENT_WAIT + HANGUP)?;
    let talk = Duration::from_secs(1);
    artifacts.extend(converse(network, "served", "fxo", talk, || Ok(()))?);
    gateway.remove()?;
    Ok(artifacts)
}

/// Registers both phones, and refuses each caller without the right credentials.
fn authenticate(network: &PrivateNetwork, image: &str) -> anyhow::Result<Vec<PathBuf>> {
    let gateway = network.gateway(image, &shipped_settings()?)?;
    let mut artifacts = register(network, "authenticated")?;
    for (name, user, authenticate, password) in [
        ("wrong-password", "fxo", true, "wrongFixtureCredential"),
        ("unknown-caller", "unknown", true, PASSWORD),
        ("unauthenticated", "fxo", false, PASSWORD),
    ] {
        let scenario = scenario(user, false, false, authenticate, password, Duration::ZERO);
        let refused = caller(network, name, user, &scenario, Duration::from_secs(8))?
            .finish(|| {
                let channels = gateway.channels()?;
                ensure!(
                    channels.as_array().is_some_and(Vec::is_empty),
                    "the gateway admitted a caller without valid credentials"
                );
                Ok(())
            })
            .with_context(|| format!("SIP authentication case {name}"))?;
        super::check_client_report(&network::counters(&refused)?)?;
        artifacts.extend(refused);
    }
    gateway.remove()?;
    Ok(artifacts)
}
