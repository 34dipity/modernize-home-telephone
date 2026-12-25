const DOCKERFILE: &str = include_str!("../../deploy/rusterisk/Dockerfile");
const MANIFEST: &str = include_str!("../../crates/phone-server/Cargo.toml");
const LOCK: &str = include_str!("../../Cargo.lock");

fn revision_after<'a>(text: &'a str, marker: &str) -> Vec<&'a str> {
    text.match_indices(marker)
        .map(|(start, _)| {
            let rest = &text[start + marker.len()..];
            let end = rest
                .find(|character: char| !character.is_ascii_hexdigit())
                .unwrap_or(rest.len());
            &rest[..end]
        })
        .collect()
}

#[test]
fn the_telephone_server_and_the_gateway_come_from_one_revision() {
    let requested = revision_after(LOCK, "34dipity/Rusterisk?rev=");
    assert!(!requested.is_empty());
    let deployed = revision_after(DOCKERFILE, "34dipity/Rusterisk/tar.gz/");
    let [deployed] = deployed[..] else {
        panic!("{deployed:?}");
    };
    assert_eq!(deployed.len(), 40, "{deployed}");
    let manifest: toml::Value = toml::from_str(MANIFEST).unwrap();
    let client = &manifest["dependencies"]["rusterisk-client"];
    let resolved = revision_after(LOCK, &format!("34dipity/Rusterisk?rev={deployed}#"));
    assert_eq!(resolved.len(), requested.len());
    let mut used: Vec<_> = client["rev"].as_str().into_iter().collect();
    used.extend(requested.into_iter().chain(resolved));
    used.dedup();
    assert_eq!(used, [deployed]);
}
