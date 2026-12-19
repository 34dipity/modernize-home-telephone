use phone_plugin_ntfy::Ntfy;

#[tokio::test]
async fn an_unreachable_server_accepts_no_notification() {
    let address = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let ntfy = Ntfy::new(
        &format!("http://{address}"),
        "calls",
        "token",
        "https://telephone.example",
        true,
    )
    .unwrap();
    assert!(
        ntfy.publish(uuid::Uuid::nil(), "0312345678", None, 0)
            .await
            .is_err()
    );
}
