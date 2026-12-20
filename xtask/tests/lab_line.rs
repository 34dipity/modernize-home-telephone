use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
};
use xtask::{lab_line::LabLine, sip_fixture::LabCall};

fn status(address: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    write!(stream, "{request} HTTP/1.1\r\nHost: lab\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap().to_owned()
}

fn requested(
    requests: &[&str],
    dial: impl FnMut(LabCall) -> anyhow::Result<()> + Send,
) -> Vec<String> {
    let line = LabLine::bind().unwrap();
    assert!(line.address().ip().is_loopback());
    std::thread::scope(|scope| {
        let serving = scope.spawn(|| line.serve(dial));
        let statuses = requests
            .iter()
            .map(|request| status(line.address(), request))
            .collect();
        line.stop().unwrap();
        serving.join().unwrap().unwrap();
        statuses
    })
}

#[test]
fn each_accepted_request_places_the_described_call() {
    let mut scenarios = vec![];
    let statuses = requested(
        &[
            "POST /calls/0312345678/2000/5000",
            "POST /calls/anonymous/100/200",
        ],
        |call| {
            scenarios.push(call.scenario("line-password"));
            Ok(())
        },
    );
    assert_eq!(statuses, ["HTTP/1.1 202 Accepted"; 2]);
    let [first, second] = scenarios.try_into().unwrap();
    for (scenario, number, patience, talk) in [
        (first, "0312345678", 2000, 5000),
        (second, "anonymous", 100, 200),
    ] {
        assert!(scenario.contains(&format!("From: <sip:{number}@")));
        assert!(scenario.contains(&format!("timeout=\"{patience}\" ontimeout=\"abandon\"")));
        assert!(scenario.contains(&format!("timeout=\"{talk}\" ontimeout=\"leave\"")));
    }
}

#[test]
fn an_unclear_request_places_no_call() {
    let requests = [
        "GET /calls/1/1/1",
        "POST /calls/1/1",
        "POST /calls/1/1/1/1",
        "POST /calls/x/1/1",
        "POST /calls/1/-1/1",
        "POST /other/1/1/1",
    ];
    let mut calls = 0;
    let statuses = requested(&requests, |_| {
        calls += 1;
        Ok(())
    });
    assert_eq!(statuses, ["HTTP/1.1 400 Bad Request"; 6]);
    assert_eq!(calls, 0);
}

#[test]
fn a_refused_call_reports_the_busy_line_and_keeps_serving() {
    let mut calls = 0;
    let statuses = requested(&["POST /calls/1/1/1", "POST /calls/2/1/1"], |_| {
        calls += 1;
        anyhow::ensure!(calls > 1, "the line is busy");
        Ok(())
    });
    assert_eq!(statuses, ["HTTP/1.1 409 Conflict", "HTTP/1.1 202 Accepted"]);
}

#[test]
fn a_connection_without_a_request_keeps_the_line_serving() {
    let line = LabLine::bind().unwrap();
    std::thread::scope(|scope| {
        let serving = scope.spawn(|| line.serve(|_| Ok(())));
        drop(TcpStream::connect(line.address()).unwrap());
        assert_eq!(
            status(line.address(), "POST /calls/1/1/1"),
            "HTTP/1.1 202 Accepted"
        );
        line.stop().unwrap();
        serving.join().unwrap().unwrap();
    });
}
