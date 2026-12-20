use phone_server::{
    config::{CallRecording, Config},
    recordings::{self, TemporaryAudio},
    store::Store,
};
use std::path::Path;

const SAVED: u64 = 1000;

async fn storage(directory: &Path) -> (Config, Store) {
    let recording: CallRecording = toml::from_str(&format!(
        "enabled = true\nmax_seconds = 60\ngateway_spool_dir = '{}'\n",
        directory.join("spool").display()
    ))
    .unwrap();
    let mut config = Config {
        data_dir: directory.join("data"),
        ..Config::default()
    };
    config.storage.recording_limit_bytes = recording.maximum_bytes() * 4 + SAVED;
    config.recording = Some(recording);
    std::fs::create_dir(&config.data_dir).unwrap();
    let store = Store::open(&directory.join("phone.sqlite")).await.unwrap();
    (config, store)
}

fn save(path: &Path, bytes: u64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![0; usize::try_from(bytes).unwrap()]).unwrap();
}

#[tokio::test]
async fn saved_audio_counts_toward_the_limit_in_every_folder() {
    for folder in [
        "data/recordings",
        "data/recording-cache",
        "spool",
        "spool/recording",
        "spool/recording/calls",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let (config, store) = storage(directory.path()).await;
        save(&directory.path().join(folder).join("first.wav"), SAVED);
        assert!(
            recordings::capacity(&config, &store).await.unwrap(),
            "{folder} left too little room"
        );
        save(&directory.path().join(folder).join("second.wav"), 1);
        assert!(
            !recordings::capacity(&config, &store).await.unwrap(),
            "{folder} wasn't counted"
        );
    }
}

#[tokio::test]
async fn a_folder_below_the_recording_folders_stops_new_recordings() {
    let directory = tempfile::tempdir().unwrap();
    let (config, store) = storage(directory.path()).await;
    std::fs::create_dir_all(directory.path().join("spool/recording/calls/deeper")).unwrap();
    let error = recordings::capacity(&config, &store).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "recording spool contains an unsupported entry"
    );
}

#[tokio::test]
async fn temporary_audio_is_private_and_leaves_with_its_last_user() {
    let directory = tempfile::tempdir().unwrap();
    let audio = TemporaryAudio::create(directory.path(), None)
        .await
        .unwrap();
    let path = audio.path().to_owned();
    assert!(path.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    drop(audio);
    assert!(!path.exists());
}
