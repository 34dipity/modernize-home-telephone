#[test]
fn a_public_core_decision_without_a_production_caller_is_refused() {
    let core = [
        (
            "",
            "pub mod timers;\npub fn decide() -> bool { helper() }\npub fn helper() -> bool { true }\npub fn unused() {}\nfn private() {}\n",
        ),
        ("timers", "pub fn expired() -> bool { false }\n"),
    ];
    let production = [
        "use phone_core::decide as choose;\nfn run() -> bool {\n    choose()\n}\nfn later() {\n    unused();\n    expired();\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["timers::expired", "unused"]
    );
}
#[test]
fn a_core_decision_called_only_by_unit_tests_is_refused() {
    let core = [("", "pub fn decide() {}\n")];
    let production = [
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn decides() {\n        phone_core::decide();\n    }\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["decide"]
    );
}
