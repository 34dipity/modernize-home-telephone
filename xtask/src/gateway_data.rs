//! The calls and settings that a gateway keeps for itself.

use crate::manager::{CALL_RELEASE_SCHEMA, RUSTERISK_RELEASE_SCHEMA, copy_tree};
use std::path::Path;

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
        copy_tree(&data, &backup.join(name))?;
    }
    Ok(())
}
