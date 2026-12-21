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
        ["Kind::idle", "Line", "Line::acquire"]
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
fn repository_core_decisions_have_production_callers() {
    let error = xtask::assurance::core_callers("..".as_ref()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "public phone-core decisions lack a production caller: CallId, CallId::get, CallId::new, Classification, Line, Line::acquire, Line::owner, Line::release, Playback, Playback::acknowledge, Playback::acknowledged_bytes, Playback::played_ms, Playback::queued_bytes, Playback::sent, Playback::total_bytes, classified_route, timers::Timeout, timers::expired"
    );
}
#[test]
fn a_public_core_type_needs_a_production_caller() {
    let core = [(
        "",
        "pub enum Classification { Spam, Human }\npub struct Number(u64);\npub fn decide() -> Option<Route> { None }\npub enum Route { Ring(Detail) }\npub struct Detail;\n",
    )];
    let production =
        ["use phone_core::Number;\nfn run(number: Number) {\n    phone_core::decide();\n}\n"];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["Classification"]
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
        ["Id", "Id::get", "Id::new"]
    );
}
#[test]
fn a_private_core_helper_passes_on_its_callers() {
    let core = [(
        "",
        "pub fn decide() -> bool { helper() }\nfn helper() -> bool { inner() }\npub fn inner() -> bool { true }\npub struct Number(u64);\nimpl Number {\n    pub fn from_dial() -> Self { Self::digits() }\n    fn digits() -> Self { Self::from_key() }\n    pub const fn from_key() -> Self { Self(1) }\n}\npub fn unused() {}\n",
    )];
    let production = [
        "use phone_core::Number;\nfn run() {\n    phone_core::decide();\n    Number::from_dial();\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["unused"]
    );
}
