mod support;

use xtask::manager::{Image, Release, compatible, systemd_unit, verify_identity};

#[test]
fn restore_relocates_the_recording_spool_and_preserves_the_nas_identity() {
    let root = tempfile::tempdir().unwrap();
    let backup = root.path().join("backup");
    std::fs::create_dir_all(backup.join("config")).unwrap();
    let archive = uuid::Uuid::new_v4();
    let original = uuid::Uuid::new_v4();
    std::fs::write(backup.join("config/homephone.toml"), format!("instance_id='{original}'\ndata_dir='/srv/telephone/data'\n[recording]\ngateway_spool_dir='/srv/telephone/spool'\n[recording.nas]\narchive_id='{archive}'\n")).unwrap();
    xtask::bundle::seal(&backup, xtask::bundle::Kind::Backup).unwrap();
    let restored = root.path().canonicalize().unwrap().join("restored");
    xtask::manager::restore(&backup, &restored).unwrap();
    let config: toml::Value =
        toml::from_str(&std::fs::read_to_string(restored.join("config/homephone.toml")).unwrap())
            .unwrap();
    assert_eq!(
        config["recording"]["gateway_spool_dir"].as_str().unwrap(),
        restored.join("spool").to_str().unwrap()
    );
    assert_eq!(
        config["recording"]["nas"]["archive_id"].as_str().unwrap(),
        archive.to_string()
    );
    assert_ne!(
        config["instance_id"].as_str().unwrap(),
        original.to_string()
    );
}

/// An installation whose server answers each request with the same response, and reports each body.
fn served(
    directory: &std::path::Path,
    schema: u32,
    response: &'static str,
) -> std::sync::mpsc::Receiver<String> {
    use std::io::Write;
    for child in ["config", "run", "spool"] {
        std::fs::create_dir_all(directory.join(child)).unwrap();
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let request = String::from_utf8(support::read_request(&mut socket)).unwrap();
            let (_, body) = request.split_once("\r\n\r\n").unwrap();
            let _ = sender.send(body.to_owned());
            socket.write_all(response.as_bytes()).unwrap();
        }
    });
    let config = format!(
        "instance_id = '{}'\nlisten = '{address}'\ndata_dir = '{}'\n",
        uuid::Uuid::new_v4(),
        directory.join("data").display()
    );
    std::fs::write(directory.join("config/homephone.toml"), config).unwrap();
    let token = format!("HOMEPHONE_API_TOKEN={}\n", "a".repeat(32));
    std::fs::write(directory.join("config/secrets.env"), token).unwrap();
    let image = |name: &str| Image {
        reference: format!("{name}:pinned"),
        fingerprint: "b".repeat(64),
    };
    let release = Release {
        schema,
        source: "a".repeat(64),
        architecture: "arm64".into(),
        app: image("app"),
        gateway: image("gateway"),
    };
    let release = serde_json::to_vec(&release).unwrap();
    std::fs::write(directory.join("config/images.json"), release).unwrap();
    requests
}

const DONE: &str = "HTTP/1.1 204 Done\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

#[test]
fn a_stop_first_refuses_new_calls_and_then_stops_the_gateway() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().canonicalize().unwrap().join("installation");
    let requests = served(&directory, 3, DONE);
    // No container of this installation exists, so only the request has an effect.
    let _ = xtask::manager::stop(&directory);
    let body: serde_json::Value = serde_json::from_str(&requests.recv().unwrap()).unwrap();
    assert_eq!(body["refuse_calls"], true, "{body}");
    let installation = xtask::manager::Installation::open(&directory).unwrap();
    let [first, second, _] = installation.stop_order();
    assert!(first.ends_with("-gateway"), "{first}");
    assert!(second.ends_with("-app"), "{second}");
}

#[test]
fn every_release_understands_the_refusal_before_its_stop() {
    // The server of an earlier release refuses calls during each maintenance.
    let closing = serde_json::json!({"enabled": true, "refuse_calls": true});
    for (schema, expected) in [
        (1, serde_json::json!({"enabled": true})),
        (2, serde_json::json!({"enabled": true})),
        (3, closing),
    ] {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().canonicalize().unwrap();
        let requests = served(&directory, schema, DONE);
        let installation = xtask::manager::Installation::open(&directory).unwrap();
        installation.refuse_calls().unwrap();
        let body = requests.recv().unwrap();
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body, expected, "schema {schema}");
        assert!(directory.join("run/homephone-maintenance").is_file());
    }
}

#[test]
fn a_restored_backup_returns_the_data_of_the_gateway() {
    const SNAPSHOT: &str = "HTTP/1.1 201 Created\r\nContent-Length: 45\r\nConnection: close\r\n\r\n{\"id\":\"00000000-0000-4000-8000-000000000001\"}";
    for (schema, data) in [(2, "cache"), (3, "gateway")] {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let directory = root.join("installation");
        served(&directory, schema, SNAPSHOT);
        let snapshot = directory.join("data/.snapshots/00000000-0000-4000-8000-000000000001");
        std::fs::create_dir_all(&snapshot).unwrap();
        std::fs::write(snapshot.join("phone.sqlite"), "history").unwrap();
        std::fs::create_dir_all(directory.join(data).join("recordings")).unwrap();
        for (name, state) in [
            ("calls.sqlite3", "calls"),
            ("calls.sqlite3-wal", "newer calls"),
        ] {
            std::fs::write(directory.join(data).join(name), state).unwrap();
        }
        let installation = xtask::manager::Installation::open(&directory).unwrap();
        installation.backup(&root.join("backup")).unwrap();
        std::fs::write(directory.join(data).join("calls.sqlite3"), "migrated").unwrap();
        xtask::manager::restore_backup(&root.join("backup"), &directory).unwrap();
        let read = |name: &str| std::fs::read_to_string(directory.join(data).join(name));
        assert_eq!(
            read("calls.sqlite3").ok().as_deref(),
            Some("calls"),
            "{data}"
        );
        assert_eq!(read("calls.sqlite3-wal").unwrap(), "newer calls", "{data}");
    }
}

#[test]
fn a_pending_recovery_journal_refuses_backup_before_reading_installation_configuration() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().canonicalize().unwrap().join("installation");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory
            .parent()
            .unwrap()
            .join(".installation.operation.json"),
        "pending recovery",
    )
    .unwrap();
    let error = xtask::manager::backup(&directory, &root.path().join("backup")).unwrap_err();
    assert!(
        format!("{error:#}").contains("pending recovery journal"),
        "{error:#}"
    );
    assert!(!root.path().join("backup").exists());
}

#[test]
fn recovery_retires_rollback_before_resuming_and_failed_retirement_never_sends_http() {
    use std::io::Write;
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().canonicalize().unwrap().join("installation");
    std::fs::create_dir_all(directory.join("config")).unwrap();
    std::fs::create_dir(directory.join("run")).unwrap();
    let marker = directory.join("run/homephone-maintenance");
    std::fs::write(&marker, "paused").unwrap();
    let journal = directory
        .parent()
        .unwrap()
        .join(".installation.operation.json");
    std::fs::write(&journal, "uncommitted rollback instruction").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::fs::write(
        directory.join("config/homephone.toml"),
        format!(
            "instance_id = '{}'\nlisten = '{address}'\ndata_dir = '{}'\n",
            uuid::Uuid::new_v4(),
            directory.join("data").display()
        ),
    )
    .unwrap();
    std::fs::write(
        directory.join("config/secrets.env"),
        format!("HOMEPHONE_API_TOKEN={}\n", "a".repeat(32)),
    )
    .unwrap();
    std::fs::write(
        directory.join("config/images.json"),
        serde_json::to_vec(&Release {
            schema: 1,
            source: "a".repeat(64),
            architecture: "arm64".into(),
            app: Image {
                reference: "app:pinned".into(),
                fingerprint: "b".repeat(64),
            },
            gateway: Image {
                reference: "gateway:pinned".into(),
                fingerprint: "c".repeat(64),
            },
        })
        .unwrap(),
    )
    .unwrap();
    let observed = journal.clone();
    let server_listener = listener.try_clone().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = server_listener.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .unwrap();
        support::read_request(&mut socket);
        let retired = !observed.exists();
        write!(
            socket,
            "HTTP/1.1 204 Result\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        retired
    });
    let installation = xtask::manager::Installation::open(&directory).unwrap();
    installation.resume().unwrap();
    assert!(
        server.join().unwrap(),
        "rollback was still armed when call admission resumed"
    );
    listener.set_nonblocking(true).unwrap();
    std::fs::create_dir(&journal).unwrap();
    std::fs::write(&marker, "paused").unwrap();
    assert!(installation.resume().is_err());
    assert!(marker.is_file());
    assert!(
        matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn rebuilding_a_source_cannot_replace_the_previous_deployment_image_reference() {
    let source = "a".repeat(64);
    let first = xtask::manager::image_references(&source, uuid::Uuid::from_u128(1)).unwrap();
    let second = xtask::manager::image_references(&source, uuid::Uuid::from_u128(2)).unwrap();
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    assert!(xtask::manager::image_references("invalid", uuid::Uuid::nil()).is_err());
}

#[test]
fn administrative_paths_resolve_existing_aliases_and_refuse_parent_traversal() {
    let root = tempfile::tempdir().unwrap();
    let nested = root.path().join("installation");
    std::fs::create_dir(&nested).unwrap();
    assert!(xtask::manager::absolute(&nested.join("../installation/backup")).is_err());
    assert_eq!(
        xtask::manager::absolute(&nested.join("./backup")).unwrap(),
        nested.canonicalize().unwrap().join("backup")
    );
    #[cfg(unix)]
    {
        let alias = root.path().join("alias");
        std::os::unix::fs::symlink(&nested, &alias).unwrap();
        assert_eq!(
            xtask::manager::absolute(&alias.join("backup")).unwrap(),
            nested.canonicalize().unwrap().join("backup")
        );
    }
}

#[test]
fn quiescence_is_persisted_before_http_and_refusal_removes_only_a_new_marker() {
    use std::io::Write;
    for (status, existing) in [(204, false), (409, false), (409, true)] {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().canonicalize().unwrap();
        std::fs::create_dir(directory.join("config")).unwrap();
        std::fs::create_dir(directory.join("run")).unwrap();
        let marker = directory.join("run/homephone-maintenance");
        if existing {
            std::fs::write(&marker, b"paused").unwrap();
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let observed_marker = marker.clone();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            support::read_request(&mut socket);
            let observed = observed_marker.is_file();
            write!(
                socket,
                "HTTP/1.1 {status} Result\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            observed
        });
        std::fs::write(directory.join("config/homephone.toml"),format!("instance_id = '{}'\nlisten = '{address}'\ndata_dir = '{}'\napi_token_env = 'HOMEPHONE_API_TOKEN'\n",uuid::Uuid::new_v4(),directory.join("data").display())).unwrap();
        std::fs::write(
            directory.join("config/secrets.env"),
            format!("HOMEPHONE_API_TOKEN={}\n", "a".repeat(32)),
        )
        .unwrap();
        std::fs::write(
            directory.join("config/images.json"),
            serde_json::to_vec(&Release {
                schema: 1,
                source: "a".repeat(64),
                architecture: "arm64".into(),
                app: Image {
                    reference: "app:pinned".into(),
                    fingerprint: "b".repeat(64),
                },
                gateway: Image {
                    reference: "gateway:pinned".into(),
                    fingerprint: "c".repeat(64),
                },
            })
            .unwrap(),
        )
        .unwrap();
        let installation = xtask::manager::Installation::open(&directory).unwrap();
        let result = installation.maintenance(true);
        assert_eq!(result.is_ok(), status == 204, "{result:?}");
        assert!(
            server.join().unwrap(),
            "quiescence was not durable before the request"
        );
        assert_eq!(marker.is_file(), existing || status == 204);
    }
}

#[test]
fn deployment_requires_arm64_immutable_images_and_the_exact_service_identity() {
    let image = Image {
        reference: "homephone:source-abc".into(),
        fingerprint: "a".repeat(64),
    };
    let release = Release {
        schema: 1,
        source: "b".repeat(64),
        architecture: "arm64".into(),
        app: image.clone(),
        gateway: image,
    };
    compatible(&release, "arm64").unwrap();
    assert!(compatible(&release, "amd64").is_err());
    let mut malformed = release.clone();
    malformed.app.fingerprint = "latest".into();
    assert!(compatible(&malformed, "arm64").is_err());
    let id = uuid::Uuid::new_v4();
    verify_identity(&serde_json::json!({"instance_id":id}), id).unwrap();
    assert!(verify_identity(&serde_json::json!({"instance_id":uuid::Uuid::new_v4()}), id).is_err());
    assert!(verify_identity(&serde_json::json!({"healthy":true}), id).is_err());
}

#[test]
fn boot_units_preserve_paths_and_use_the_supervised_lifecycle() {
    let unit = systemd_unit(
        std::path::Path::new("/opt/home phone/homephone"),
        std::path::Path::new("/srv/home phone"),
        "1000",
    )
    .unwrap();
    assert!(unit.contains("Requires=docker.service"));
    assert!(unit.contains("After=network-online.target docker.service"));
    assert!(
        unit.contains(
            "ExecStart=\"/opt/home phone/homephone\" boot --directory \"/srv/home phone\""
        )
    );
    assert!(
        unit.contains(
            "ExecStop=\"/opt/home phone/homephone\" stop --directory \"/srv/home phone\""
        )
    );
    assert!(
        systemd_unit(
            std::path::Path::new("/opt/a\nb"),
            std::path::Path::new("/srv/phone"),
            "root"
        )
        .is_err()
    );
}

#[test]
fn boot_units_retry_until_the_gateway_address_is_ready() {
    for engine in [
        xtask::container::Engine::Docker,
        xtask::container::Engine::Podman,
    ] {
        let unit = xtask::manager::systemd_unit_for_engine(
            std::path::Path::new("/opt/homephone"),
            std::path::Path::new("/srv/phone"),
            "1000",
            engine,
        )
        .unwrap();
        let (head, service) = unit.split_once("[Service]\n").unwrap();
        assert!(head.lines().any(|line| line == "StartLimitIntervalSec=0"));
        for setting in ["Restart=on-failure", "RestartSec=5"] {
            assert!(service.lines().any(|line| line == setting), "{unit}");
        }
    }
}
