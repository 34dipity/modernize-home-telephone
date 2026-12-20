use std::{
    io::{ErrorKind, Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
use xtask::sip_fixture::{LabCall, LabLine};

fn status(address: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    write!(stream, "{request} HTTP/1.1\r\nHost: lab\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap().to_owned()
}

/// Ends the line after a check, also when that check fails.
struct Stop<'line>(&'line LabLine);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.0.stop() {
            eprintln!("the line keeps serving: {error:#}");
        }
    }
}

fn serving<T>(
    dial: impl FnMut(LabCall) -> anyhow::Result<()> + Send,
    check: impl FnOnce(SocketAddr) -> T,
) -> T {
    serving_on(&LabLine::bind().unwrap(), dial, check)
}

fn serving_on<T>(
    line: &LabLine,
    dial: impl FnMut(LabCall) -> anyhow::Result<()> + Send,
    check: impl FnOnce(SocketAddr) -> T,
) -> T {
    assert!(line.address().ip().is_loopback());
    std::thread::scope(|scope| {
        let server = scope.spawn(|| line.serve(dial));
        let stop = Stop(line);
        let checked = check(line.address());
        drop(stop);
        server.join().unwrap().unwrap();
        checked
    })
}

fn requested(
    requests: &[&str],
    dial: impl FnMut(LabCall) -> anyhow::Result<()> + Send,
) -> Vec<String> {
    serving(dial, |address| {
        let statuses = requests.iter().map(|request| status(address, request));
        statuses.collect()
    })
}

#[test]
fn a_failed_check_still_ends_the_line() {
    let check = || serving(|_| Ok(()), |_| panic!("failed check"));
    assert!(std::panic::catch_unwind(check).is_err());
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
        "POST /stop",
        "POST /stop/1",
    ];
    let mut calls = 0;
    let statuses = requested(&requests, |_| {
        calls += 1;
        Ok(())
    });
    assert_eq!(statuses, ["HTTP/1.1 400 Bad Request"; 8]);
    assert_eq!(calls, 0);
}

#[test]
fn a_web_page_places_no_call() {
    let mut calls = 0;
    let requests = ["https://page.example", "http://localhost:8787", "null"]
        .map(|origin| format!("POST /calls/1/1/1 HTTP/1.1\r\nOrigin: {origin}\r\nX-Rest:"));
    let statuses = requested(&requests.each_ref().map(String::as_str), |_| {
        calls += 1;
        Ok(())
    });
    assert_eq!(statuses, ["HTTP/1.1 400 Bad Request"; 3]);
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

/// Sends single bytes until the line answers or closes, and reports whether it did so in time.
fn trickles_until_cut_off(address: SocketAddr) -> bool {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_millis(1)))
        .unwrap();
    (0..4000).any(|_| {
        let open = stream.write_all(b"a").and_then(|()| stream.read(&mut [0]));
        !open
            .is_err_and(|error| matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut))
    })
}

#[test]
fn a_slow_request_loses_its_connection_and_keeps_the_line_serving() {
    let line = LabLine::waiting(Duration::from_millis(100)).unwrap();
    let (cut_off, status) = serving_on(
        &line,
        |_| Ok(()),
        |address| {
            let cut_off = trickles_until_cut_off(address);
            (cut_off, status(address, "POST /calls/1/1/1"))
        },
    );
    assert!(cut_off, "the line kept waiting for a slow request");
    assert_eq!(status, "HTTP/1.1 202 Accepted");
}

#[test]
fn a_connection_without_a_request_keeps_the_line_serving() {
    let status = serving(
        |_| Ok(()),
        |address| {
            drop(TcpStream::connect(address).unwrap());
            status(address, "POST /calls/1/1/1")
        },
    );
    assert_eq!(status, "HTTP/1.1 202 Accepted");
}
