//! A scriptable loopback HTTP server for tests that need a real socket.
//!
//! ```text
//! let server = LoopbackServer::start(|request| Reply::send(ok("hi")));
//! transport.execute(&HttpRequest::get(server.url("/")));
//! assert_eq!(server.received().len(), 1);
//! ```
//!
//! The handler runs once per request and answers with a [`Reply`]: bytes,
//! pauses and an optional close, in order. A connection stays open for further
//! requests until the reply closes it or the client hangs up, so pooling is
//! observable through [`Received::connection`].
//!
//! For two hosts that point at each other, [`LoopbackServer::bind`] both first,
//! read their URLs, then [`Listening::serve`] each.
//!
//! Server threads are detached; they end with the test process.

// Each test binary uses its own part of this module.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use network::Url;

pub mod vectors;

/// One request as the server read it.
#[derive(Clone, Debug)]
pub struct Received {
    connection: usize,
    method: String,
    target: String,
    fields: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Received {
    /// Which accepted connection carried it, counting from zero.
    pub const fn connection(&self) -> usize {
        self.connection
    }

    /// The request method as written, such as `GET`.
    pub fn method(&self) -> &str {
        &self.method
    }

    /// The request target, such as `/path?query`.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The first header of this name, compared without regard to case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The payload, as long as `Content-Length` said.
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

#[derive(Debug)]
enum Step {
    Send(Vec<u8>),
    Pause(Duration),
    Close,
}

/// What the server does after reading a request.
#[derive(Debug, Default)]
pub struct Reply(Vec<Step>);

impl Reply {
    /// Write `bytes` and keep the connection open.
    pub fn send(bytes: impl Into<Vec<u8>>) -> Self {
        Self::default().then_send(bytes)
    }

    /// Close without sending a byte.
    pub fn hang_up() -> Self {
        Self::default().then_close()
    }

    /// Write more, after whatever came before.
    pub fn then_send(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.0.push(Step::Send(bytes.into()));
        self
    }

    /// Wait before the next step.
    pub fn then_pause(mut self, pause: Duration) -> Self {
        self.0.push(Step::Pause(pause));
        self
    }

    /// Shut the connection, which also ends the reply.
    pub fn then_close(mut self) -> Self {
        self.0.push(Step::Close);
        self
    }

    /// Whether the connection survives this reply.
    fn play(self, stream: &mut TcpStream) -> bool {
        for step in self.0 {
            match step {
                Step::Send(bytes) => {
                    if stream.write_all(&bytes).is_err() {
                        return false;
                    }
                }
                Step::Pause(pause) => thread::sleep(pause),
                Step::Close => {
                    let _ = stream.shutdown(Shutdown::Both);
                    return false;
                }
            }
        }
        true
    }
}

/// A complete response: status line, `headers`, a `Content-Length`, `body`.
pub fn response(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut head = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let _ = write!(head, "Content-Length: {}\r\n\r\n", body.len());
    let mut wire = head.into_bytes();
    wire.extend_from_slice(body);
    wire
}

/// A `200` of `text/plain`.
pub fn ok(body: &str) -> Vec<u8> {
    response("200 OK", &[("Content-Type", "text/plain")], body.as_bytes())
}

/// A bodiless redirect; `status` is the whole `302 Found`.
pub fn redirect(status: &str, location: &str) -> Vec<u8> {
    response(status, &[("Location", location)], b"")
}

/// A bound port that is not answering yet.
#[derive(Debug)]
pub struct Listening {
    listener: TcpListener,
    port: u16,
}

impl Listening {
    pub fn url(&self, target: &str) -> Url {
        loopback_url("127.0.0.1", self.port, target)
    }

    /// The same server under another host name, which is another origin.
    pub fn url_on_localhost(&self, target: &str) -> Url {
        loopback_url("localhost", self.port, target)
    }

    pub fn serve(
        self,
        handler: impl Fn(&Received) -> Reply + Send + Sync + 'static,
    ) -> LoopbackServer {
        let log = Arc::new(Mutex::new(Vec::new()));
        let server = LoopbackServer {
            port: self.port,
            log: Arc::clone(&log),
        };
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for (connection, stream) in self.listener.incoming().flatten().enumerate() {
                let (handler, log) = (Arc::clone(&handler), Arc::clone(&log));
                thread::spawn(move || converse(connection, stream, handler.as_ref(), &log));
            }
        });
        server
    }
}

/// A running server on `127.0.0.1`.
#[derive(Debug)]
pub struct LoopbackServer {
    port: u16,
    log: Arc<Mutex<Vec<Received>>>,
}

impl LoopbackServer {
    pub fn bind() -> Listening {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port is free");
        let port = listener.local_addr().expect("a bound address").port();
        Listening { listener, port }
    }

    pub fn start(handler: impl Fn(&Received) -> Reply + Send + Sync + 'static) -> Self {
        Self::bind().serve(handler)
    }

    pub fn url(&self, target: &str) -> Url {
        loopback_url("127.0.0.1", self.port, target)
    }

    /// Every request read so far, in arrival order.
    pub fn received(&self) -> Vec<Received> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn loopback_url(host: &str, port: u16, target: &str) -> Url {
    Url::parse(&format!("http://{host}:{port}{target}")).expect("a loopback URL parses")
}

fn converse(
    connection: usize,
    stream: TcpStream,
    handler: &(impl Fn(&Received) -> Reply + ?Sized),
    log: &Mutex<Vec<Received>>,
) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    while let Some(request) = read_request(connection, &mut reader) {
        log.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        if !handler(&request).play(&mut writer) {
            return;
        }
    }
}

fn read_request(connection: usize, reader: &mut impl BufRead) -> Option<Received> {
    let request_line = read_text_line(reader)?;
    let mut words = request_line.split(' ');
    let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut fields = Vec::new();
    loop {
        let line = read_text_line(reader)?;
        let Some((name, value)) = line.split_once(':') else {
            break;
        };
        fields.push((name.to_owned(), value.trim().to_owned()));
    }
    let mut request = Received {
        connection,
        method,
        target,
        fields,
        body: Vec::new(),
    };
    let length = request
        .header("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    request.body = vec![0; length];
    reader.read_exact(&mut request.body).ok()?;
    Some(request)
}

fn read_text_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    Some(line.trim_end().to_owned())
}
