use anyhow::{Context, anyhow};
use xtask::diagnosis::verdict;

const PARTS: [&str; 4] = ["images", "service", "containers", "phone listener"];

#[test]
fn diagnostics_fail_and_name_each_unusable_part() {
    verdict(PARTS.map(|part| (part, Ok(())))).unwrap();
    for failed in PARTS {
        let parts = PARTS.map(|part| {
            let state = if part == failed {
                Err(anyhow!("refused")).context("read the state")
            } else {
                Ok(())
            };
            (part, state)
        });
        assert_eq!(
            verdict(parts).unwrap_err().to_string(),
            format!("installation diagnostics failed: {failed}: read the state: refused")
        );
    }
}

#[test]
fn diagnostics_report_every_unusable_part_at_once() {
    let error = verdict(PARTS.map(|part| (part, Err(anyhow!("missing"))))).unwrap_err();
    for part in PARTS {
        assert!(
            error.to_string().contains(&format!("{part}: missing")),
            "{error}"
        );
    }
}
