/// Fails when the diagnostics found an unusable part, and names each one with its cause.
pub fn verdict(
    parts: impl IntoIterator<Item = (&'static str, anyhow::Result<()>)>,
) -> anyhow::Result<()> {
    let failures: Vec<String> = parts
        .into_iter()
        .filter_map(|(part, state)| state.err().map(|error| format!("{part}: {error:#}")))
        .collect();
    anyhow::ensure!(
        failures.is_empty(),
        "installation diagnostics failed: {}",
        failures.join("; ")
    );
    Ok(())
}
