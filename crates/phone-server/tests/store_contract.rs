use phone_server::{
    model::{Call, Phase, Rule, Settings},
    store::Store,
};

#[tokio::test]
async fn a_second_service_cannot_recover_another_services_live_database() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("phone.sqlite");
    let first = Store::open(&path).await.unwrap();
    assert!(Store::open(&path).await.is_err());
    drop(first);
    assert!(Store::open(&path).await.is_ok());
}

#[tokio::test]
async fn committed_calls_events_and_settings_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("phone.sqlite");
    let store = Store::open(&path).await.unwrap();
    let call = Call::offered("0312345678".into(), "inbound".into(), 100);
    let event = store.save(&call, "incoming", 100).await.unwrap();
    assert!(event.id > 0);
    assert_eq!(event.call.as_ref(), Some(&call));
    let settings = Settings {
        rules: [("0312345678".into(), Rule::Allow)].into(),
        ..Settings::default()
    };
    store.set_settings(&settings).await.unwrap();
    drop(store);
    let reopened = Store::open(&path).await.unwrap();
    assert_eq!(reopened.get(call.id).await.unwrap(), Some(call.clone()));
    assert_eq!(reopened.calls().await.unwrap(), vec![call]);
    assert_eq!(reopened.settings().await.unwrap(), settings);
}

#[tokio::test]
async fn calls_stored_before_directory_labels_load_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("phone.sqlite");
    let store = Store::open(&path).await.unwrap();
    let mut labeled = Call::offered("0775511234".into(), "inbound".into(), 100);
    labeled.caller_label = Some("さくら病院（病院・診療所）".into());
    store.save(&labeled, "incoming", 100).await.unwrap();
    drop(store);
    let mut legacy = Call::offered("0312345678".into(), "inbound".into(), 50);
    legacy.phase = Phase::Ended;
    legacy.ended_at = Some(51);
    let mut payload = serde_json::to_value(&legacy).unwrap();
    payload.as_object_mut().unwrap().remove("caller_label");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO calls(id,phase,started_at,ended_at,payload) VALUES(?1,'ended',50,51,?2)",
            [legacy.id.to_string(), payload.to_string()],
        )
        .unwrap();
    let reopened = Store::open(&path).await.unwrap();
    assert_eq!(reopened.get(legacy.id).await.unwrap(), Some(legacy));
    assert_eq!(
        reopened
            .get(labeled.id)
            .await
            .unwrap()
            .unwrap()
            .caller_label,
        labeled.caller_label
    );
}

#[tokio::test]
async fn database_also_refuses_two_active_external_calls() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("phone.sqlite")).await.unwrap();
    let first = Call::offered("1".into(), "inbound".into(), 100);
    let second = Call::offered("2".into(), "outbound".into(), 101);
    store.save(&first, "incoming", 100).await.unwrap();
    assert!(store.save(&second, "incoming", 101).await.is_err());
    assert_eq!(store.calls().await.unwrap(), vec![first]);
}

#[tokio::test]
async fn recovery_marks_interruption_once_and_releases_the_line() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("phone.sqlite")).await.unwrap();
    let call = Call::offered("1".into(), "inbound".into(), 100);
    store.save(&call, "incoming", 100).await.unwrap();
    assert_eq!(store.recover(200).await.unwrap(), 1);
    assert_eq!(store.recover(201).await.unwrap(), 0);
    let recovered = store.get(call.id).await.unwrap().unwrap();
    assert_eq!(recovered.phase, Phase::Ended);
    assert_eq!(recovered.reason.as_deref(), Some("service_restart"));
    assert_eq!(recovered.ended_at, Some(200));
    store
        .save(
            &Call::offered("2".into(), "inbound".into(), 202),
            "incoming",
            202,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn delivery_retries_preserve_event_identity_and_obey_deadlines() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("phone.sqlite")).await.unwrap();
    let call = Call::offered("1".into(), "inbound".into(), 100);
    let event = store.save(&call, "incoming", 100).await.unwrap();
    let due = store.due(100).await.unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id, event.id);
    assert_eq!(due[0].attempts, 0);
    store.retry(event.id, 100).await.unwrap();
    assert!(store.due(104).await.unwrap().is_empty());
    let retried = store.due(105).await.unwrap();
    assert_eq!(retried[0].id, event.id);
    assert_eq!(retried[0].attempts, 1);
    store.delivered(event.id).await.unwrap();
    assert!(store.due(u32::MAX.into()).await.unwrap().is_empty());
}

#[tokio::test]
async fn ingress_schema_migration_preserves_previous_calls_and_refuses_future_versions() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("phone.sqlite");
    let store = Store::open(&path).await.unwrap();
    let mut call = Call::offered("1".into(), "inbound".into(), 100);
    call.phase = Phase::Ended;
    call.ended_at = Some(101);
    store.save(&call, "ended", 101).await.unwrap();
    store
        .with(|connection| {
            connection.execute_batch("DROP TABLE call_ingress; PRAGMA user_version=1;")?;
            Ok(())
        })
        .await
        .unwrap();
    drop(store);
    let store = Store::open(&path).await.unwrap();
    assert_eq!(store.get(call.id).await.unwrap(), Some(call));
    let version: u32 = store
        .with(|connection| {
            Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
        })
        .await
        .unwrap();
    assert_eq!(version, 3);
    store
        .with(|connection| {
            connection.pragma_update(None, "user_version", 4)?;
            Ok(())
        })
        .await
        .unwrap();
    drop(store);
    assert!(Store::open(&path).await.is_err());
}

#[tokio::test]
async fn a_failed_ingress_migration_preserves_the_previous_schema() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("phone.sqlite");
    let store = Store::open(&path).await.unwrap();
    let mut call = Call::offered("1".into(), "inbound".into(), 100);
    call.phase = Phase::Ended;
    call.ended_at = Some(101);
    store.save(&call, "ended", 101).await.unwrap();
    store.with(|connection| {
        connection.execute_batch("DROP TABLE call_ingress; PRAGMA user_version=1; UPDATE calls SET payload='malformed';")?;
        Ok(())
    }).await.unwrap();
    drop(store);
    assert!(Store::open(&path).await.is_err());
    let database = rusqlite::Connection::open(&path).unwrap();
    let version: u32 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
    let tables: i64 = database
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name='call_ingress'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0);
}
