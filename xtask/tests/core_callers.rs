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
#[test]
fn a_core_method_needs_a_production_caller_of_its_own_type() {
    let core = [(
        "",
        "pub struct Kind;\nimpl Kind {\n    pub fn decide(self) -> bool { self.check() }\n    pub fn check(self) -> bool { true }\n    pub fn idle(self) {}\n}\npub struct Line;\nimpl Line {\n    pub fn acquire(self) {}\n}\n",
    )];
    let production = [
        "use phone_core::Kind;\nstruct Line;\nimpl Line {\n    fn acquire(&self) {}\n}\nfn run(kind: Kind) -> bool {\n    Line.acquire();\n    kind.decide()\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["Kind::idle", "Line::acquire"]
    );
}
#[test]
fn a_call_inside_a_macro_counts_as_a_production_caller() {
    let core = [(
        "",
        "pub fn decide() -> bool { true }\npub struct Kind;\nimpl Kind {\n    pub fn check(&self) -> bool { true }\n}\npub fn unused() {}\n",
    )];
    let production = [
        "use phone_core::Kind;\nfn run(kind: &Kind) {\n    let _ = vec![Entry { ok: phone_core::decide() }; usize::from(kind.check())];\n    println!(\"{}\", unused);\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["unused"]
    );
}
#[test]
fn a_core_method_reached_through_another_decision_needs_its_type_there() {
    let core = [(
        "",
        "pub fn decide() -> u64 { Inner::new(1).get() }\npub struct Inner(u64);\nimpl Inner {\n    pub fn new(value: u64) -> Self { Self(value) }\n    pub fn get(self) -> u64 { self.0 }\n}\npub struct Id(u64);\nimpl Id {\n    pub fn new(value: u64) -> Self { Self(value) }\n    pub fn get(self) -> u64 { self.0 }\n}\n",
    )];
    let production = ["fn run() -> u64 {\n    phone_core::decide()\n}\n"];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["Id::get", "Id::new"]
    );
}
