use xtask::bundle::{self, Kind};

#[test]
fn package_sources_match_the_selected_gateway_generation() {
    for schema in [
        xtask::manager::RUSTERISK_RELEASE_SCHEMA,
        xtask::manager::CALL_RELEASE_SCHEMA,
    ] {
        let root = tempfile::tempdir().unwrap();
        sample(root.path());
        let release_path = root.path().join("release.json");
        let mut release: xtask::manager::Release =
            serde_json::from_slice(&std::fs::read(&release_path).unwrap()).unwrap();
        release.schema = schema;
        std::fs::write(&release_path, serde_json::to_vec(&release).unwrap()).unwrap();
        let manifest = root.path().join("manifest.json");
        std::fs::remove_file(&manifest).unwrap();
        bundle::seal(root.path(), Kind::Package).unwrap();
        assert!(xtask::package::validate(root.path()).is_err());
        std::fs::rename(
            root.path().join("gateway-source/asterisk.tar.gz"),
            root.path().join("gateway-source/rusterisk.tar.gz"),
        )
        .unwrap();
        std::fs::remove_file(&manifest).unwrap();
        bundle::seal(root.path(), Kind::Package).unwrap();
        xtask::package::validate(root.path()).unwrap();
    }
}

fn sample(root: &std::path::Path) {
    for name in [
        "homephone",
        "app.tar",
        "gateway.tar",
        "gateway-source/asterisk.tar.gz",
        "source/Cargo.toml",
        "source/Cargo.lock",
        "source/LICENSE-MIT",
        "source/LICENSE-APACHE",
    ] {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "fixture").unwrap();
    }
    let source = xtask::package::source_identity(&root.join("source")).unwrap();
    let release = serde_json::json!({"schema":1,"architecture":"arm64","source":source,"app":{"reference":"homephone-app:fixture","fingerprint":"1".repeat(64)},"gateway":{"reference":"homephone-gateway:fixture","fingerprint":"2".repeat(64)}});
    std::fs::write(
        root.join("release.json"),
        serde_json::to_vec(&release).unwrap(),
    )
    .unwrap();
    bundle::seal(root, Kind::Package).unwrap();
}
#[test]
fn packages_require_the_binary_images_and_matching_corresponding_sources_before_docker_effects() {
    let directory = tempfile::tempdir().unwrap();
    sample(directory.path());
    xtask::package::validate(directory.path()).unwrap();
    for name in [
        "homephone",
        "app.tar",
        "gateway.tar",
        "gateway-source/asterisk.tar.gz",
        "source/Cargo.toml",
        "source/Cargo.lock",
        "source/LICENSE-MIT",
        "source/LICENSE-APACHE",
    ] {
        std::fs::remove_file(directory.path().join(name)).unwrap();
        std::fs::remove_file(directory.path().join("manifest.json")).unwrap();
        bundle::seal(directory.path(), Kind::Package).unwrap();
        assert!(
            xtask::package::validate(directory.path()).is_err(),
            "{name}"
        );
        std::fs::write(directory.path().join(name), "fixture").unwrap();
    }
    std::fs::write(
        directory.path().join("source/Cargo.toml"),
        "different source",
    )
    .unwrap();
    std::fs::remove_file(directory.path().join("manifest.json")).unwrap();
    bundle::seal(directory.path(), Kind::Package).unwrap();
    assert!(xtask::package::validate(directory.path()).is_err());
}

#[test]
fn every_image_compiles_the_sources_of_its_own_checkout() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let sources = xtask::package::source_files(&root).unwrap();
    let recipes: Vec<_> = sources
        .keys()
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or_default();
            name.starts_with("Dockerfile")
        })
        .collect();
    assert!(recipes.iter().any(|path| path.starts_with("deploy/")));
    assert!(recipes.iter().any(|path| path.starts_with("verification/")));
    for path in recipes {
        let recipe = std::fs::read_to_string(root.join(path)).unwrap();
        for mount in recipe
            .split_whitespace()
            .filter(|option| option.starts_with("--mount=type=cache,"))
        {
            assert!(
                !mount
                    .split(',')
                    .any(|field| matches!(field, "target=/build/target" | "target=/src/target")),
                "{path} shares compiled files between checkouts: {mount}"
            );
        }
    }
}
