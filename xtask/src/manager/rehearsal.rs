const HTTP_OK: u16 = 200;
const CALL_COMPLETION_ATTEMPTS: usize = 120;
const CALL_POLL_INTERVAL_MS: u64 = 100;
const SAMPLE_LENGTH: std::time::Duration = std::time::Duration::from_secs(1);
const SAMPLE_CALLER: &str = "0312345678";
const SAMPLE_ANSWER: std::time::Duration = std::time::Duration::from_secs(30);

use super::*;
use std::collections::{BTreeMap, BTreeSet};

const OPERATIONS: [&str; 3] = [
    "successful-update",
    "failed-candidate",
    "interrupted-update",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    schema: u32,
    source: String,
    instance_id: uuid::Uuid,
    sample_id: uuid::Uuid,
    successful_update: bool,
    failed_candidate_recovered: bool,
    journal_recovered: bool,
    restored_installation_booted: bool,
    console_restarted: bool,
    recording_sha256: String,
    artifacts: String,
    manifests: BTreeMap<String, String>,
}
pub fn check_report(root: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let report: Evidence = serde_json::from_slice(bytes)?;
    ensure!(
        report.schema == 2
            && report.source == crate::package::source_identity(root)?
            && report.successful_update
            && report.failed_candidate_recovered
            && report.journal_recovered
            && report.restored_installation_booted
            && report.console_restarted,
        "missing or stale deployment evidence"
    );
    ensure!(
        phone_core::artifact::RelativePath::parse(report.artifacts.as_bytes()).is_some()
            && report.artifacts.starts_with(".cache/deployment/")
            && report.manifests.len() == OPERATIONS.len(),
        "invalid deployment artifact inventory"
    );
    let directory = root.join(report.artifacts);
    for operation in OPERATIONS {
        let backup = directory.join(operation);
        ensure!(
            report.manifests.get(operation)
                == Some(&bundle::digest(&backup.join("manifest.json"))?),
            "deployment manifest changed"
        );
        bundle::verify(&backup, Kind::Backup)?;
    }
    ensure!(
        bundle::digest(
            &directory.join(format!("restored/data/recordings/{}.wav", report.sample_id))
        )? == report.recording_sha256,
        "restored recording changed"
    );
    Ok(())
}
pub fn evidence() -> anyhow::Result<()> {
    check_report(
        Path::new("."),
        &std::fs::read(".cache/assurance/deployment.json")?,
    )
}

fn calls(installation: &Installation) -> anyhow::Result<Vec<serde_json::Value>> {
    let response = installation.client.request(Operation::Calls)?;
    ensure!(response.status == HTTP_OK, "lab history is unavailable");
    Ok(serde_json::from_value(
        response.body.context("missing lab history")?,
    )?)
}
fn new_call(
    installation: &Installation,
    known: &BTreeSet<String>,
    expected: impl Fn(&serde_json::Value) -> bool,
) -> anyhow::Result<uuid::Uuid> {
    for _ in 0..CALL_COMPLETION_ATTEMPTS {
        for call in calls(installation)? {
            let id = call["id"].as_str().context("invalid sample identity")?;
            if !known.contains(id) && expected(&call) {
                return Ok(uuid::Uuid::parse_str(id)?);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(CALL_POLL_INTERVAL_MS));
    }
    anyhow::bail!("the sample call did not reach its expected state")
}
fn sample(installation: &Installation, directory: &Path) -> anyhow::Result<uuid::Uuid> {
    let previous = calls(installation)?;
    ensure!(
        previous.iter().all(|call| call["phase"] == "ended"),
        "lab rehearsal requires an idle line"
    );
    let known = previous
        .iter()
        .filter_map(|call| call["id"].as_str().map(str::to_owned))
        .collect();
    let password = crate::sip_fixture::gateway_password(&installation.directory)?;
    let handset = crate::sip_fixture::Handset::answering(directory, &password)?;
    let mut caller =
        crate::sip_fixture::CallerLine::new(&directory.join("caller"), password.clone());
    caller.dial(&crate::sip_fixture::LabCall::new(
        SAMPLE_CALLER,
        SAMPLE_ANSWER,
        SAMPLE_LENGTH * 10,
    )?)?;
    let id = new_call(installation, &known, |call| call["phase"] == "connected")?;
    std::thread::sleep(SAMPLE_LENGTH);
    ensure!(
        installation.client.request(Operation::Hangup(id))?.status == HTTP_OK,
        "the lab refused to end the sample call"
    );
    new_call(installation, &known, |call| {
        call["phase"] == "ended"
            && call["processing"] == "complete"
            && call["recording"]["status"] == "available"
    })?;
    handset.finish(directory)?;
    caller.finish()?;
    Ok(id)
}
fn retire_synthetic_release(running: &Release) -> anyhow::Result<()> {
    let (synthetic, _) = image_references(&"0".repeat(SHA256_HEX_DIGITS), uuid::Uuid::nil())?;
    output(crate::container::command()?.args([
        "image",
        "tag",
        &running.app.reference,
        &synthetic,
    ]))?;
    let observed = [
        synthetic.as_str(),
        &running.app.reference,
        &running.gateway.reference,
    ];
    let listed: Vec<_> = release_images()?
        .into_iter()
        .filter(|reference| observed.contains(&local_reference(reference)))
        .collect();
    ensure!(
        listed.len() == observed.len(),
        "the engine did not list the rehearsal release images"
    );
    remove_images(&superseded_references(
        &listed,
        &container_images()?,
        &[running],
    ))?;
    ensure!(
        inspect(&synthetic).is_err(),
        "retirement kept a superseded release image"
    );
    verify_images(running)
}
pub fn run(directory: &Path) -> anyhow::Result<()> {
    require_lab(directory)?;
    let directory = absolute(directory)?;
    let source = crate::package::source_identity(Path::new("."))?;
    let installation = Installation::open(&directory)?;
    ensure!(
        installation.release.source == source,
        "rebuild the lab for the current sources before deployment verification"
    );
    installation.health()?;
    installation.verify_console_restart()?;
    let relative = Path::new(".cache/deployment").join(uuid::Uuid::new_v4().to_string());
    let run = absolute(&relative)?;
    private_directory(&run)?;
    let sample = sample(&installation, &run.join("sample"))?;
    let recording = PathBuf::from("data/recordings").join(format!("{sample}.wav"));
    let expected = bundle::digest(&directory.join(&recording))?;
    ensure!(
        crate::gateway_data::mention(&installation.directory, sample)?,
        "the gateway kept no data of the sample call"
    );
    let restored = run.join("restored");
    let operation = (|| -> anyhow::Result<()> {
        replace(
            &directory,
            installation.release.clone(),
            &run.join("successful-update"),
            None,
            Retention::AllReleases,
        )?;
        retire_synthetic_release(&installation.release)?;
        let mut broken = installation.release.clone();
        broken.app = broken.gateway.clone();
        let failed = replace(
            &directory,
            broken,
            &run.join("failed-candidate"),
            None,
            Retention::AllReleases,
        );
        ensure!(
            failed.is_err(),
            "the deliberately invalid app unexpectedly passed candidate health"
        );
        Installation::open(&directory)?.health()?;
        ensure!(
            bundle::digest(&directory.join(&recording))? == expected,
            "candidate recovery changed a recording"
        );
        ensure!(
            crate::gateway_data::mention(&directory, sample)?,
            "candidate recovery lost the data of the gateway"
        );
        let crash_backup = run.join("interrupted-update");
        backup(&directory, &crash_backup)?;
        installation.maintenance(true)?;
        atomic_json(
            &journal_path(&directory)?,
            &Journal {
                schema: 1,
                backup: crash_backup.clone(),
                previous: installation.release.clone(),
                committed: false,
            },
        )?;
        installation.stop_containers()?;
        std::fs::remove_file(directory.join(&recording))?;
        boot(&directory)?;
        ensure!(
            bundle::digest(&directory.join(&recording))? == expected,
            "journal recovery did not restore the recording"
        );
        restore(&crash_backup, &restored)?;
        let recovered = Installation::open(&restored)?;
        ensure!(
            recovered.id != installation.id,
            "a restored installation must have its own identity"
        );
        stop(&directory)?;
        boot(&restored)?;
        Installation::open(&restored)?.health()?;
        ensure!(
            bundle::digest(&restored.join(&recording))? == expected,
            "restore changed the recording"
        );
        ensure!(
            crate::gateway_data::mention(&restored, sample)?,
            "restore lost the data of the gateway"
        );
        stop(&restored)?;
        boot(&directory)?;
        Ok(())
    })();
    let cleanup = (|| -> anyhow::Result<()> {
        if restored.join("config/images.json").is_file() {
            Installation::open(&restored)?.stop_containers()?;
        }
        boot(&directory)
    })();
    crate::update_flow::with_recovery(operation, cleanup)?;
    ensure!(
        source == crate::package::source_identity(Path::new("."))?,
        "sources changed during deployment rehearsal"
    );
    let report = Evidence {
        schema: 2,
        source,
        instance_id: installation.id,
        sample_id: sample,
        successful_update: true,
        failed_candidate_recovered: true,
        journal_recovered: true,
        restored_installation_booted: true,
        console_restarted: true,
        recording_sha256: expected,
        artifacts: relative.to_str().context("invalid deployment path")?.into(),
        manifests: OPERATIONS
            .into_iter()
            .map(|operation| {
                Ok((
                    operation.into(),
                    bundle::digest(&run.join(operation).join("manifest.json"))?,
                ))
            })
            .collect::<anyhow::Result<_>>()?,
    };
    check_report(Path::new("."), &serde_json::to_vec(&report)?)?;
    atomic_json(Path::new(".cache/assurance/deployment.json"), &report)?;
    println!("Deployment rehearsal passed; evidence: .cache/assurance/deployment.json");
    Ok(())
}
