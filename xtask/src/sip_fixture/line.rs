use super::{CALLER_SETUP, CallerLine, Handset, LabCall, gateway_password};
use anyhow::{Context, ensure};
use std::{
    io::{Read as _, Write as _},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_REQUEST_BYTES: u64 = 4096;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// Places lab calls for a test that runs in a container and can't start another one.
pub struct LabLine {
    listener: TcpListener,
    // A caller never learns this name, so the runner alone ends the line.
    ending: String,
    patience: Duration,
}

enum Request {
    Call(LabCall),
    Stop,
}

fn read(stream: &TcpStream, ending: &str, patience: Duration) -> anyhow::Result<Request> {
    let deadline = Instant::now() + patience;
    let mut bytes = vec![];
    let mut stream = stream.take(MAX_REQUEST_BYTES);
    while !bytes.ends_with(b"\r\n\r\n") {
        let left = deadline.saturating_duration_since(Instant::now());
        ensure!(!left.is_zero(), "the request took too long");
        stream.get_ref().set_read_timeout(Some(left))?;
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        bytes.extend(byte);
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut headers);
    request.parse(&bytes)?;
    ensure!(request.method == Some("POST"), "a lab request uses POST");
    // Browsers name the page in this header, and the test's own client sends none.
    let page = |header: &httparse::Header<'_>| header.name.eq_ignore_ascii_case("origin");
    ensure!(
        !request.headers.iter().any(page),
        "a web page can't place a lab call"
    );
    let path = request.path.context("missing request path")?;
    if path == ending {
        return Ok(Request::Stop);
    }
    let parts: Vec<_> = path.split('/').collect();
    let ["", "calls", number, patience, talk] = parts[..] else {
        anyhow::bail!("expected /calls/NUMBER/PATIENCE_MS/TALK_MS");
    };
    let [patience, talk] = [patience, talk].map(|value| value.parse().map(Duration::from_millis));
    Ok(Request::Call(LabCall::new(number, patience?, talk?)?))
}

fn respond(mut stream: &TcpStream, status: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

impl LabLine {
    pub fn bind() -> anyhow::Result<Self> {
        Self::waiting(REQUEST_TIMEOUT)
    }

    /// Binds a line that waits at most `patience` for each request.
    pub fn waiting(patience: Duration) -> anyhow::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?,
            ending: format!("/stop/{}", uuid::Uuid::new_v4()),
            patience,
        })
    }

    pub fn address(&self) -> SocketAddr {
        // A bound listener always has an address, and the fallback reaches no service.
        self.listener
            .local_addr()
            .unwrap_or_else(|_| SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
    }

    /// Dials each requested call until `stop` ends the service.
    pub fn serve(&self, mut dial: impl FnMut(LabCall) -> anyhow::Result<()>) -> anyhow::Result<()> {
        loop {
            let (stream, _) = self.listener.accept()?;
            let status = match read(&stream, &self.ending, self.patience) {
                Ok(Request::Stop) => return Ok(()),
                Ok(Request::Call(call)) => match dial(call) {
                    Ok(()) => "202 Accepted",
                    Err(error) => {
                        eprintln!("lab call refused: {error:#}");
                        "409 Conflict"
                    }
                },
                Err(error) => {
                    eprintln!("lab request refused: {error:#}");
                    "400 Bad Request"
                }
            };
            if let Err(error) = respond(&stream, status) {
                eprintln!("lab response failed: {error}");
            }
        }
    }

    pub fn stop(&self) -> anyhow::Result<()> {
        let mut stream = TcpStream::connect(self.listener.local_addr()?)?;
        write!(stream, "POST {} HTTP/1.1\r\n\r\n", self.ending)?;
        Ok(())
    }
}

impl CallerLine {
    /// Registers a handset, restarts the gateway, and calls until the caller gives up.
    /// The handset must ring without another registration, and then stop.
    pub fn abandon_after(
        &mut self,
        directory: &Path,
        restart: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<[PathBuf; 2]> {
        let handset = Handset::ringing(directory, &self.password)?;
        restart()?;
        self.dial(&LabCall::new(
            "0312345678",
            Duration::from_secs(5),
            Duration::ZERO,
        )?)?;
        handset
            .finish(directory)
            .context("the handset did not finish after the caller gave up")?;
        self.finish()?;
        Ok(["csv", "log"].map(|kind| directory.join(format!("handset.{kind}"))))
    }
}

pub fn lab_call(directory: &Path, number: &str, patience: u64, talk: u64) -> anyhow::Result<()> {
    crate::manager::require_lab(directory)?;
    let call = LabCall::new(
        number,
        Duration::from_secs(patience),
        Duration::from_secs(talk),
    )?;
    let artifacts = Path::new(".cache/lab-calls").join(uuid::Uuid::new_v4().to_string());
    let mut line = CallerLine::new(&artifacts, gateway_password(directory)?);
    line.dial(&call)?;
    line.finish_within(call.longest() + CALLER_SETUP)
}
