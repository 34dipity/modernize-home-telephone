use phone_core::{Playback, Refusal};

#[test]
fn playback_tracks_only_acknowledged_pcmu_and_rejects_reordered_marks() {
    let empty = Playback::default();
    assert_eq!(empty.played_ms(), 0);
    let sent = empty.sent(160).unwrap().sent(80).unwrap();
    assert_eq!(sent.queued_bytes(), 240);
    let played = sent.acknowledge(160).unwrap();
    assert_eq!(played.total_bytes(), 240);
    assert_eq!(played.acknowledged_bytes(), 160);
    assert_eq!(played.played_ms(), 20);
    assert_eq!(played.queued_bytes(), 80);
    assert_eq!(
        played.acknowledge(159),
        Err(Refusal::InvalidAcknowledgement)
    );
    assert_eq!(
        played.acknowledge(241),
        Err(Refusal::InvalidAcknowledgement)
    );
    assert_eq!(played.acknowledge(240).unwrap().queued_bytes(), 0);
    assert_eq!(
        empty.sent(u64::MAX).unwrap().sent(1),
        Err(Refusal::Overflow)
    );
}
