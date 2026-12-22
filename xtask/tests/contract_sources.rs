#[test]
fn contract_sources_require_a_production_caller_for_each_core_decision() {
    std::env::set_current_dir("..").unwrap();
    assert_eq!(
        xtask::assurance::contract_sources().map_err(|error| error.to_string()),
        Ok(())
    );
}
