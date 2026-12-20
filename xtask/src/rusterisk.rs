pub use crate::asterisk::Configuration;
use crate::operations::{finish_cleanup, private_directory, private_file, sync_parent};
use anyhow::{Context, ensure};
use phone_core::home::{BROWSER, EVERY_PHONE, HANDSET, RECORDINGS_ACCOUNT};
use std::{
    collections::BTreeMap,
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::Path,
};

const SIP_PORT: u16 = 5060;

fn phones_reach(address: IpAddr, lab: bool) -> bool {
    let address = address.to_canonical();
    (lab || !address.is_loopback())
        && !address.is_unspecified()
        && !address.is_multicast()
        && address != IpAddr::V4(Ipv4Addr::BROADCAST)
}

// The telephone server ends an unanswered call earlier, so this limit applies while it is away.
const RING_SECONDS: u16 = 60;
// The telephone adapter calls this name for every call from the outside line.
const INCOMING: &str = "home";

/// Writes the settings of the gateway that offers its calls to the telephone server.
pub fn call_settings(config: &Configuration<'_>) -> anyhow::Result<String> {
    crate::asterisk::validate_credentials(config)?;
    ensure!(
        phones_reach(config.address, config.lab),
        "the gateway needs an address that phones can reach"
    );
    let outside = ["+", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .map(|prefix| {
            format!(
                "\n[[routes]]\nfrom = [\"{HANDSET}\", \"{BROWSER}\"]\nprefix = \"{prefix}\"\ntrunk = \"fxo\"\napplication = \"homephone\"\n"
            )
        })
        .concat();
    Ok(format!(
        r#"sip = "{listener}"
http = "127.0.0.1:8088"
audio_ports = {{ first = 10000, last = 10099 }}

[management]
username = "{RECORDINGS_ACCOUNT}"
password = "{server}"
read_only = false

[applications.homephone]
password = "{server}"
destinations = ["{EVERY_PHONE}", "{HANDSET}"]
media = true

[extensions.{HANDSET}]
username = "handset"
password = "{gateway}"
timeout = {RING_SECONDS}

[extensions.{BROWSER}]
username = "browser"
password = "{browser}"
webrtc = true
timeout = {RING_SECONDS}

[groups.{EVERY_PHONE}]
members = ["{HANDSET}", "{BROWSER}"]
timeout = {RING_SECONDS}

[trunks.fxo]
username = "fxo"
password = "{gateway}"

[[routes]]
from = ["fxo"]
number = "{INCOMING}"
application = "homephone"
destination = "{HANDSET}"
{outside}"#,
        listener = SocketAddr::new(config.address, SIP_PORT),
        server = config.ari_password,
        browser = config.browser_password,
        gateway = config.gateway_password,
    ))
}

pub fn render(config: &Configuration<'_>) -> anyhow::Result<BTreeMap<String, String>> {
    crate::asterisk::validate_credentials(config)?;
    ensure!(
        phones_reach(config.address, config.lab),
        "the gateway needs an address that phones can reach"
    );
    let listen = if config.lab {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        config.address
    };
    let bind = SocketAddr::new(listen, SIP_PORT);
    let mut sip = format!(
        "[udp]\ntype=transport\nprotocol=udp\nbind={bind}\nexternal_media_address={address}\n[ws]\ntype=transport\nprotocol=ws\nbind=127.0.0.1\nexternal_media_address={address}\n",
        address = config.address
    );
    for (name, transport, context, password) in [
        ("fxo", "udp", "home-carrier", config.gateway_password),
        ("handset", "udp", "home-outbound", config.gateway_password),
        ("browser", "ws", "home-outbound", config.browser_password),
    ] {
        sip.push_str(&format!("[{name}-auth]\ntype=auth\nusername={name}\npassword={password}\n[{name}]\ntype=aor\nmax_contacts=1\nremove_existing=yes\n[{name}]\ntype=endpoint\ntransport={transport}\nauth={name}-auth\noutbound_auth={name}-auth\naors={name}\ncontext={context}\ndisallow=all\nallow=ulaw,alaw\ndtmf_mode=rfc4733\n"));
        if name == "browser" {
            sip.push_str("webrtc=yes\n");
        }
    }
    if config.lab {
        sip.push_str(&format!("[lab-carrier-auth]\ntype=auth\nusername=lab-carrier\npassword={password}\n[lab-carrier]\ntype=aor\ncontact=sip:127.0.0.1:5070\n[lab-carrier]\ntype=endpoint\ntransport=udp\nauth=lab-carrier-auth\noutbound_auth=lab-carrier-auth\naors=lab-carrier\ncontext=home-carrier\ndisallow=all\nallow=ulaw\n", password = config.gateway_password));
    }
    Ok(BTreeMap::from([
        (
            "http.conf".into(),
            "[general]\nenabled=yes\nbindaddr=127.0.0.1\nbindport=8088\n".into(),
        ),
        (
            "ari.conf".into(),
            format!(
                "[general]\nenabled=yes\n[homephone]\ntype=user\nread_only=no\npassword={}\n",
                config.ari_password
            ),
        ),
        (
            "rtp.conf".into(),
            "[general]\nrtpstart=10000\nrtpend=10099\n".into(),
        ),
        (
            "musiconhold.conf".into(),
            "[default]\nmode=files\ndirectory=moh\nsort=alpha\n".into(),
        ),
        ("extensions.conf".into(), crate::asterisk::dialplan()),
        ("pjsip.conf".into(), sip),
    ]))
}

/// Rejects a phone listener in the call settings whose address phones can't use.
pub fn check_call_listener(settings: &str, lab: bool) -> anyhow::Result<()> {
    let settings: toml::Value = toml::from_str(settings)?;
    let sip = settings
        .get("sip")
        .and_then(toml::Value::as_str)
        .unwrap_or_default();
    ensure!(
        sip.parse::<SocketAddr>()
            .is_ok_and(|listener| phones_reach(listener.ip(), lab)),
        "phones can't use sip=\"{sip}\" in config/gateway/rusterisk.toml; name the gateway's own address"
    );
    Ok(())
}

/// Rejects an installed phone listener whose address phones can't use.
pub fn check_phone_listener(sip: &str, lab: bool) -> anyhow::Result<()> {
    let mut sections: Vec<BTreeMap<&str, &str>> = Vec::new();
    for line in sip.lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            sections.push(BTreeMap::new());
        } else if let (Some(section), Some((key, value))) =
            (sections.last_mut(), line.split_once('='))
        {
            section.insert(key.trim(), value.trim());
        }
    }
    let mut listeners = sections.iter().filter(|section| {
        section.get("type") == Some(&"transport") && section.get("protocol") == Some(&"udp")
    });
    let listener = listeners
        .next()
        .context("config/rusterisk/pjsip.conf has no phone listener")?;
    ensure!(
        listeners.next().is_none(),
        "config/rusterisk/pjsip.conf has more than one phone listener"
    );
    let bind = listener.get("bind").copied().unwrap_or_default();
    let address = bind
        .parse::<SocketAddr>()
        .map(|address| address.ip())
        .or_else(|_| bind.parse::<IpAddr>())
        .ok()
        .filter(|address| phones_reach(*address, lab));
    ensure!(
        address.is_some(),
        "phones can't use bind={bind} in config/rusterisk/pjsip.conf, and the gateway ends each answered call after 32 seconds; set bind to the gateway's own address"
    );
    Ok(())
}

pub fn write(directory: &Path, files: &BTreeMap<String, String>) -> anyhow::Result<()> {
    write_as(directory, "rusterisk", files)
}

fn write_as(directory: &Path, name: &str, files: &BTreeMap<String, String>) -> anyhow::Result<()> {
    let target = directory.join(name);
    let staging = directory.join(format!(".{name}-{}.partial", uuid::Uuid::new_v4()));
    private_directory(&staging)?;
    let result = (|| {
        for (name, body) in files {
            private_file(&staging.join(name), body.as_bytes())?;
        }
        fs::rename(&staging, &target)?;
        sync_parent(&target)
    })();
    if result.is_err() && staging.exists() {
        return finish_cleanup(result, fs::remove_dir_all(staging));
    }
    result
}

pub fn is_lab(installation: &toml::Value) -> anyhow::Result<bool> {
    match installation.get("mode").and_then(toml::Value::as_str) {
        Some("lab") => Ok(true),
        Some("production") => Ok(false),
        _ => anyhow::bail!("unknown telephone installation mode"),
    }
}

/// Writes the settings of the call API once, from the previous settings of an installation.
pub fn prepare_calls(installation: &Path) -> anyhow::Result<()> {
    let directory = installation.join("config");
    if directory.join("gateway").try_exists()? {
        let settings = fs::symlink_metadata(directory.join("gateway/rusterisk.toml"));
        ensure!(
            settings.is_ok_and(|settings| settings.is_file()),
            "config/gateway/rusterisk.toml must be a regular file"
        );
        return Ok(());
    }
    prepare_existing(installation)?;
    let sip = fs::read_to_string(directory.join("rusterisk/pjsip.conf"))?;
    let secrets = fs::read_to_string(directory.join("secrets.env"))?;
    let input = installed(&directory, &sip, &secrets)?;
    // Nobody maintains the settings of a lab, and earlier releases simulated a caller there.
    if input.lab {
        return write_calls(&directory, &input);
    }
    // Every call setting names the listener by itself, and earlier releases wrote other listeners.
    let comparable = |body: &str| {
        let bind = |line: &&str| !line.starts_with("bind=");
        body.lines()
            .filter(bind)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for (name, expected) in render(&input)? {
        let installed = fs::read_to_string(directory.join("rusterisk").join(&name))?;
        ensure!(
            comparable(&installed) == comparable(&expected),
            "a custom config/rusterisk/{name} needs explicit settings in config/gateway/rusterisk.toml"
        );
    }
    write_calls(&directory, &input)
}

/// Writes the settings of the call API into the configuration of an installation.
pub fn write_calls(directory: &Path, config: &Configuration<'_>) -> anyhow::Result<()> {
    let files = BTreeMap::from([("rusterisk.toml".into(), call_settings(config)?)]);
    write_as(directory, "gateway", &files)
}

/// Reads the address, the credentials, and the mode that an installation keeps across gateways.
fn installed<'a>(
    directory: &Path,
    sip: &str,
    secrets: &'a str,
) -> anyhow::Result<Configuration<'a>> {
    let boot: toml::Value = toml::from_str(&fs::read_to_string(directory.join("homephone.toml"))?)?;
    let credential = |key: &str| -> anyhow::Result<&'a str> {
        let mut values = secrets
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter_map(|(name, value)| (name == key).then_some(value));
        let value = values.next().context("missing telephone credential")?;
        ensure!(values.next().is_none(), "duplicate telephone credential");
        Ok(value)
    };
    Ok(Configuration {
        address: sip
            .lines()
            .find_map(|line| line.strip_prefix("external_media_address="))
            .context("missing advertised gateway address")?
            .parse()?,
        lab: is_lab(&boot)?,
        ari_password: credential("HOMEPHONE_ARI_PASSWORD")?,
        browser_password: credential("HOMEPHONE_SIP_PASSWORD")?,
        gateway_password: credential("HOMEPHONE_GATEWAY_PASSWORD")?,
    })
}

pub fn prepare_existing(directory: &Path) -> anyhow::Result<()> {
    let directory = directory.join("config");
    let native = directory.join("rusterisk");
    match fs::symlink_metadata(&native) {
        Ok(metadata) => {
            ensure!(metadata.is_dir(), "config/rusterisk must be a directory");
            for name in [
                "http.conf",
                "ari.conf",
                "pjsip.conf",
                "rtp.conf",
                "extensions.conf",
                "musiconhold.conf",
            ] {
                ensure!(
                    fs::symlink_metadata(native.join(name))
                        .with_context(|| format!("missing config/rusterisk/{name}"))?
                        .is_file(),
                    "config/rusterisk/{name} must be a regular file"
                );
            }
            return Ok(());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let secrets = fs::read_to_string(directory.join("secrets.env"))?;
    let sip = fs::read_to_string(directory.join("pjsip.conf"))?;
    let input = installed(&directory, &sip, &secrets)?;
    let mut files = render(&input)?;
    let previous = crate::asterisk::render(&input)?;
    for (name, expected) in previous {
        if name != "extensions.conf" {
            let installed = fs::read_to_string(directory.join(&name))?;
            ensure!(
                installed == expected
                    || (name == "pjsip.conf"
                        && installed
                            == expected
                                .replace("identify_by=auth_username,username\n", "")
                                .replace("match=127.0.0.1:5070\n", "match=127.0.0.1\n")),
                "custom {name} requires an explicit config/rusterisk configuration"
            );
        }
    }
    files.insert(
        "extensions.conf".into(),
        fs::read_to_string(directory.join("extensions.conf"))?,
    );
    write(&directory, &files)
}
