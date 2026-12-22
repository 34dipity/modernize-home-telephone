const REMOVED: &str = "pub struct CallId(u64);\nimpl CallId {\n    pub const fn new(value: u64) -> Self { Self(value) }\n    pub const fn get(self) -> u64 { self.0 }\n}\npub struct Line { owner: Option<CallId> }\nimpl Line {\n    pub const fn owner(self) -> Option<CallId> { self.owner }\n    pub fn acquire(self, id: CallId) -> Self { Self { owner: Some(id) } }\n    pub fn release(self, _id: CallId) -> Self { Self { owner: None } }\n}\npub enum Classification { Spam, Human }\npub fn classified_route(classification: Classification) -> Route {\n    match classification { Classification::Spam => Route::End, Classification::Human => Route::Ring }\n}\npub struct Playback { sent: u64, acknowledged: u64 }\nimpl Playback {\n    pub const fn total_bytes(self) -> u64 { self.sent }\n    pub const fn acknowledged_bytes(self) -> u64 { self.acknowledged }\n    pub fn sent(self, bytes: u64) -> Self { Self { sent: bytes, ..self } }\n    pub fn acknowledge(self, bytes: u64) -> Self { Self { acknowledged: bytes, ..self } }\n    pub fn played_ms(self) -> u64 { self.acknowledged / 8 }\n    pub fn queued_bytes(self) -> u64 { self.sent - self.acknowledged }\n}\n";
const TIMERS: &str = "use crate::Phase;\npub enum Timeout { None, End }\npub fn expired(phase: Phase, elapsed: u64) -> Timeout {\n    if phase == Phase::Offered && elapsed >= 5 { Timeout::End } else { Timeout::None }\n}\n";
fn rust_sources(directory: &std::path::Path, sources: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            sources.push((stem, std::fs::read_to_string(&path).unwrap()));
        }
    }
}
#[test]
fn each_removed_core_decision_is_refused_if_it_returns_without_a_caller() {
    let mut core = vec![("timers".to_owned(), TIMERS.to_owned())];
    rust_sources("../crates/phone-core/src".as_ref(), &mut core);
    core.retain(|(module, _)| module != "proofs");
    for (module, source) in &mut core {
        if module == "lib" {
            module.clear();
            source.push_str(REMOVED);
        }
    }
    let mut production = vec![];
    for directory in std::fs::read_dir("../crates").unwrap() {
        let directory = directory.unwrap().path();
        if !directory.ends_with("phone-core") {
            rust_sources(&directory.join("src"), &mut production);
        }
    }
    rust_sources("../xtask/src".as_ref(), &mut production);
    let core: Vec<_> = core
        .iter()
        .map(|(module, source)| (module.as_str(), source.as_str()))
        .collect();
    let production: Vec<_> = production
        .iter()
        .map(|(_, source)| source.as_str())
        .collect();
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        [
            "CallId",
            "CallId::get",
            "CallId::new",
            "Classification",
            "Line",
            "Line::acquire",
            "Line::owner",
            "Line::release",
            "Playback",
            "Playback::acknowledge",
            "Playback::acknowledged_bytes",
            "Playback::played_ms",
            "Playback::queued_bytes",
            "Playback::sent",
            "Playback::total_bytes",
            "classified_route",
            "timers::Timeout",
            "timers::expired",
        ]
    );
}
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
fn a_core_decision_called_only_by_test_items_is_refused() {
    let core = [("", "pub fn decide() {}\npub fn check() {}\n")];
    let production = [
        "#[cfg(test)]\n#[test]\nfn decides() {\n    phone_core::decide();\n}\nstruct Kind;\nimpl Kind {\n    #[cfg(test)]\n    fn checks() {\n        phone_core::check();\n    }\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["check", "decide"]
    );
}
#[test]
fn a_public_decision_inside_an_inline_core_module_needs_a_caller() {
    let core = [(
        "",
        "pub mod extra {\n    pub fn used() {}\n    pub fn unused() {}\n}\n#[cfg(test)]\nmod tests {\n    pub fn helper() {}\n}\n",
    )];
    let production = ["fn run() {\n    phone_core::extra::used();\n}\n"];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["extra::unused"]
    );
}
#[test]
fn a_core_call_reaches_only_the_decision_its_path_names() {
    let core = [
        (
            "",
            "pub mod other;\npub mod policy;\nuse crate::policy::decide as choose;\npub fn entry() {\n    other::helper();\n    choose()\n}\npub fn helper() {}\n",
        ),
        ("other", "pub fn helper() {}\n"),
        ("policy", "pub fn decide() {}\n"),
    ];
    let production = ["fn run() {\n    phone_core::entry();\n}\n"];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["helper"]
    );
}
#[test]
fn a_production_import_applies_to_its_whole_scope_and_no_other() {
    let core = [("", "pub fn decide() {}\npub fn check() {}\n")];
    let production = [
        "fn run() {\n    choose();\n}\nuse phone_core::decide as choose;\nmod first {\n    use phone_core::check as act;\n}\nmod second {\n    fn act() {}\n    fn run() {\n        act();\n    }\n}\n",
    ];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["check"]
    );
}
#[test]
fn a_glob_import_reaches_the_decisions_it_names() {
    let core = [
        (
            "",
            "pub mod policy;\npub fn entry() {\n    use crate::policy::*;\n    decide();\n}\n",
        ),
        ("policy", "pub fn decide() {}\npub fn idle() {}\n"),
    ];
    let production = ["use phone_core::*;\nfn run() {\n    entry();\n}\n"];
    assert_eq!(
        xtask::assurance::uncalled_decisions(&core, &production).unwrap(),
        ["policy::idle"]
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
