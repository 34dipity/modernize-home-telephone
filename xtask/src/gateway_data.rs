//! The calls and settings that a gateway keeps for itself.

use crate::{
    bundle,
    manager::{CALL_RELEASE_SCHEMA, RUSTERISK_RELEASE_SCHEMA, copy_tree},
};
use std::{collections::BTreeMap, path::Path, time::Duration};

const COPIES: u32 = 5;
const COPY_AGAIN_AFTER: Duration = Duration::from_millis(200);

/// Names the directory of the installation that the gateway of a release writes.
pub const fn directory(release_schema: u32) -> Option<&'static str> {
    match release_schema {
        CALL_RELEASE_SCHEMA => Some("gateway"),
        RUSTERISK_RELEASE_SCHEMA => Some("cache"),
        _ => None,
    }
}

/// Copies the gateway data of an installation into its backup.
pub fn back_up(installation: &Path, release_schema: u32, backup: &Path) -> anyhow::Result<()> {
    let Some(name) = directory(release_schema) else {
        return Ok(());
    };
    let data = installation.join(name);
    if data.try_exists()? {
        copy_settled(&data, &backup.join(name), copy_tree)?;
    }
    Ok(())
}

/// Looks for a call in the database that the gateway of this release keeps.
pub fn mention(installation: &Path, call: uuid::Uuid) -> anyhow::Result<bool> {
    let data = installation.join("gateway");
    let call = call.to_string();
    for name in bundle::inventory(&data, bundle::Kind::Backup)?.keys() {
        let bytes = std::fs::read(data.join(name))?;
        if bytes
            .windows(call.len())
            .any(|text| text == call.as_bytes())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Repeats the copy until it equals the data, because a gateway database has several files.
fn copy_settled(
    data: &Path,
    backup: &Path,
    mut copy: impl FnMut(&Path, &Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for _ in 0..COPIES {
        copy(data, backup)?;
        if state(data)? == state(backup)? {
            return Ok(());
        }
        std::fs::remove_dir_all(backup)?;
        std::thread::sleep(COPY_AGAIN_AFTER);
    }
    anyhow::bail!("the gateway kept changing its data during the backup")
}

/// Lists the content of each file, except the index that each database reader updates.
fn state(data: &Path) -> anyhow::Result<BTreeMap<String, String>> {
    let mut files = bundle::inventory(data, bundle::Kind::Backup)?;
    files.retain(|name, _| !name.ends_with("-shm"));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::{copy_settled, copy_tree};
    use std::path::Path;

    const DATABASE: &str = "calls.sqlite3";

    /// Copies a database while the gateway writes to a file during the first copies.
    fn copied(writes: u32, file: &str) -> anyhow::Result<(u32, String)> {
        let root = tempfile::tempdir()?;
        let [data, backup] = ["data", "backup"].map(|name| root.path().join(name));
        std::fs::create_dir(&data)?;
        std::fs::write(data.join(DATABASE), "0")?;
        let mut copies = 0;
        copy_settled(&data, &backup, |source: &Path, target: &Path| {
            copy_tree(source, target)?;
            copies += 1;
            if copies <= writes {
                std::fs::write(source.join(file), copies.to_string())?;
            }
            Ok(())
        })?;
        Ok((copies, std::fs::read_to_string(backup.join(DATABASE))?))
    }

    #[test]
    fn a_call_is_found_only_in_the_data_that_contains_it() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("gateway");
        std::fs::create_dir(&data).unwrap();
        let [call, other] = [1, 2].map(uuid::Uuid::from_u128);
        std::fs::write(data.join("calls.sqlite3-wal"), format!("\0{call}\0")).unwrap();
        assert!(super::mention(root.path(), call).unwrap());
        assert!(!super::mention(root.path(), other).unwrap());
    }

    #[test]
    fn a_backup_never_mixes_two_states_of_the_gateway() {
        assert_eq!(copied(0, DATABASE).unwrap(), (1, "0".into()));
        assert_eq!(copied(2, DATABASE).unwrap(), (3, "2".into()));
    }

    #[test]
    fn a_backup_fails_while_the_gateway_keeps_writing() {
        let error = copied(u32::MAX, DATABASE).unwrap_err();
        assert!(format!("{error:#}").contains("kept changing"), "{error:#}");
    }

    #[test]
    fn a_reader_of_the_database_never_delays_a_backup() {
        let (copies, _) = copied(u32::MAX, "calls.sqlite3-shm").unwrap();
        assert_eq!(copies, 1);
    }
}
