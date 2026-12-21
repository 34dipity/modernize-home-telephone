mod support;

use std::{io::Write, net::TcpListener};
use xtask::admin_http::{Client, Operation};

#[test]
fn administration_uses_only_loopback_and_authenticates_without_a_browser_origin() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let request = support::read_request(&mut socket);
        let end = request
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
            .unwrap()
            + 4;
        let text = std::str::from_utf8(&request[..end]).unwrap();
        assert!(text.starts_with("POST /api/admin/maintenance HTTP/1.1\r\n"));
        assert!(text.contains("Authorization: Bearer fixture-token"));
        assert!(!text.contains("Origin:"));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&request[end..]).unwrap(),
            serde_json::json!({"enabled":true})
        );
        for byte in b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n" {
            socket.write_all(&[*byte]).unwrap();
        }
    });
    assert_eq!(
        Client {
            address,
            token: "fixture-token".into()
        }
        .request(Operation::Quiesce)
        .unwrap()
        .status,
        204
    );
    server.join().unwrap();
    assert!(
        Client {
            address: "192.0.2.1:8787".parse().unwrap(),
            token: "fixture-token".into()
        }
        .request(Operation::Status)
        .is_err()
    );
    assert!(
        Client {
            address,
            token: "injected\r\nHeader: value".into()
        }
        .request(Operation::Status)
        .is_err()
    );
}

#[test]
fn an_unreadable_refusal_still_names_its_status() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        support::read_request(&mut socket);
        socket
            .write_all(b"HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 13\r\nConnection: close\r\n\r\nunknown field")
            .unwrap();
    });
    let client = Client {
        address,
        token: "fixture-token".into(),
    };
    let error = client.request(Operation::RefuseCalls).err().unwrap();
    server.join().unwrap();
    assert!(format!("{error:#}").contains("HTTP 422"), "{error:#}");
}

#[test]
fn a_lab_call_ends_through_its_own_command_address() {
    let call = uuid::Uuid::from_u128(7);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let request = String::from_utf8(support::read_request(&mut socket)).unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
            .unwrap();
        request
    });
    let client = Client {
        address,
        token: "fixture-token".into(),
    };
    assert_eq!(client.request(Operation::Hangup(call)).unwrap().status, 200);
    let request = server.join().unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with(&format!("POST /api/calls/{call}/commands HTTP/1.1\r\n")));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        serde_json::json!({"action":"hangup"})
    );
}
