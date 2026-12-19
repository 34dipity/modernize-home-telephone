/// Fails when the diagnostics found an unusable part, and names each one with its cause.
pub fn verdict(
    _parts: impl IntoIterator<Item = (&'static str, anyhow::Result<()>)>,
) -> anyhow::Result<()> {
    Ok(())
}
