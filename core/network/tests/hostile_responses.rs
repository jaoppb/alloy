//! The hostile-response classes of `PRD-009`, served by a loopback server to
//! [`RealHttpTransport`]: every `MalformedPart`, `FramingDefect` and `WireLimit`
//! the reader can raise, plus a stalled peer, a redirect cycle and an untrusted
//! certificate.
//!
//! `FramingDefect::ConnectionClosedEarly` and `WireLimit::DecodedLength` have
//! no producer in the reader: a short body is `BodyShorterThanDeclared`, and a
//! decompression bomb is `DecodeDefect::CompressionRatioTooHigh`
//! (`real_transport.rs`).

#![cfg(feature = "real-transport")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use network::infrastructure::http1::message::read_line;
use network::infrastructure::socket::BoundedSocket;
use network::infrastructure::tls::TlsConnector;
use network::{
    AllowAllPolicy, ByteCap, Deadline, FramingDefect, HttpRequest, HttpTransport, MalformedPart,
    NetworkError, PhaseTimeouts, ProtocolPhase, RealHttpTransport, RedirectDefect, Url, WireLimit,
    WireLimits,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};
use support::{LoopbackServer, Reply, redirect};

fn transport() -> RealHttpTransport {
    RealHttpTransport::new()
        .unwrap()
        .with_timeouts(PhaseTimeouts::FAST)
}

/// The failure a server that answers `wire` and hangs up produces.
fn failure_under(limits: WireLimits, wire: Vec<u8>) -> NetworkError {
    let server = LoopbackServer::start(move |_| Reply::send(wire.clone()).then_close());
    transport()
        .with_limits(limits)
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .expect_err("a hostile response must not be accepted")
}

fn failure(wire: impl AsRef<[u8]>) -> NetworkError {
    failure_under(WireLimits::DEFAULT, wire.as_ref().to_vec())
}

#[track_caller]
fn assert_malformed(wire: &str, part: MalformedPart) {
    assert_eq!(
        failure(wire),
        NetworkError::malformed(ProtocolPhase::Header, part),
        "for {wire:?}"
    );
}

#[track_caller]
fn assert_framing(wire: &str, defect: FramingDefect) {
    assert_eq!(failure(wire), NetworkError::framing(defect), "for {wire:?}");
}

#[track_caller]
fn assert_limit(error: &NetworkError, expected: WireLimit, expected_phase: ProtocolPhase) {
    assert!(
        matches!(error, NetworkError::LimitExceeded { phase, limit, .. }
            if *phase == expected_phase && *limit == expected),
        "expected {expected:?} in {expected_phase}, got {error:?}"
    );
}

#[test]
fn every_malformed_head_is_named() {
    use MalformedPart as Part;
    assert_malformed("SPDY/3 200 OK\r\n\r\n", Part::StatusLineVersion);
    assert_malformed("HTTP/1.1 abc OK\r\n\r\n", Part::StatusLineCode);
    assert_malformed("HTTP/1.1 999 OK\r\n\r\n", Part::StatusLineCode);
    assert_malformed(
        "HTTP/1.1 200 OK\r\nno-separator\r\n\r\n",
        Part::HeaderSeparator,
    );
    assert_malformed("HTTP/1.1 200 OK\r\nbad name: v\r\n\r\n", Part::HeaderName);
    assert_malformed("HTTP/1.1 200 OK\r\nX-A: a\rb\r\n\r\n", Part::HeaderValue);
    assert_malformed(
        "HTTP/1.1 200 OK\r\nContent-Length: ten\r\n\r\n",
        Part::HeaderNumber,
    );
    assert_malformed(
        "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab",
        Part::ContradictoryContentLength,
    );
    assert_malformed(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
        Part::UnsupportedTransferEncoding,
    );
    assert_malformed("HTTP/1.1 200 OK\r\nX-A: 1\r\n", Part::TruncatedHead);
    assert_malformed("", Part::TruncatedHead);
}

#[test]
fn every_broken_body_framing_is_named() {
    use FramingDefect as Defect;
    const CHUNKED: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    assert_framing(
        "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc",
        Defect::BodyShorterThanDeclared,
    );
    assert_framing(&format!("{CHUNKED}zz\r\n"), Defect::ChunkSizeNotHexadecimal);
    assert_framing(&format!("{CHUNKED}\r\n"), Defect::ChunkSizeMissing);
    assert_framing(
        &format!("{CHUNKED}3\r\nabcd\r\n0\r\n\r\n"),
        Defect::ChunkTerminatorMissing,
    );
    assert_framing(&format!("{CHUNKED}3\r\nabc\r\n"), Defect::FinalChunkMissing);
}

#[test]
fn an_endless_status_line_is_refused() {
    let error = failure(format!("HTTP/1.1 200 {}", "a".repeat(9 * 1024)));
    assert_limit(&error, WireLimit::StatusLineLength, ProtocolPhase::Header);
}

#[test]
fn a_giant_header_line_is_refused() {
    let error = failure(format!(
        "HTTP/1.1 200 OK\r\nX-Huge: {}",
        "a".repeat(9 * 1024)
    ));
    assert_limit(&error, WireLimit::HeaderLineLength, ProtocolPhase::Header);
}

#[test]
fn too_many_header_fields_are_refused() {
    let error = failure(format!(
        "HTTP/1.1 200 OK\r\n{}\r\n",
        "X-A: 1\r\n".repeat(101)
    ));
    assert_limit(&error, WireLimit::HeaderCount, ProtocolPhase::Header);
}

#[test]
fn a_body_past_the_ceiling_is_refused_however_it_is_framed() {
    let capped = WireLimits::DEFAULT.with_body_cap(ByteCap::of_bytes(4));
    for wire in [
        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabcde",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nabcde\r\n0\r\n\r\n",
        "HTTP/1.1 200 OK\r\n\r\nabcde",
    ] {
        let error = failure_under(capped, wire.as_bytes().to_vec());
        assert_limit(&error, WireLimit::BodyLength, ProtocolPhase::Body);
    }
}

fn endless_chunk_line() -> NetworkError {
    failure(format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{}",
        "1".repeat(2 * 1024)
    ))
}

#[test]
fn an_endless_chunk_size_line_is_refused() {
    assert!(matches!(
        endless_chunk_line(),
        NetworkError::LimitExceeded {
            limit: WireLimit::ChunkLineLength,
            ..
        }
    ));
}

#[test]
#[ignore = "#285"]
fn an_endless_chunk_size_line_is_reported_in_the_body_phase() {
    assert_limit(
        &endless_chunk_line(),
        WireLimit::ChunkLineLength,
        ProtocolPhase::Body,
    );
}

/// A peer that sends `head` and then nothing: the exchange must end in a
/// timeout naming the phase it stalled in.
fn assert_stall_is_bounded(head: &'static str, phase: ProtocolPhase) {
    let server =
        LoopbackServer::start(move |_| Reply::send(head).then_pause(Duration::from_secs(30)));
    let started = Instant::now();

    let error = transport()
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .unwrap_err();

    assert_timeout(&error, phase);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "unbounded: {error:?}"
    );
}

#[track_caller]
fn assert_timeout(error: &NetworkError, expected: ProtocolPhase) {
    assert!(
        matches!(error, NetworkError::Timeout { phase, .. } if *phase == expected),
        "expected a timeout in {expected}, got {error:?}"
    );
}

#[test]
fn a_peer_that_stalls_in_the_head_is_abandoned() {
    assert_stall_is_bounded("HTTP/1.1 200 OK\r\n", ProtocolPhase::Header);
}

#[test]
fn a_peer_that_stalls_in_the_body_is_abandoned() {
    assert_stall_is_bounded(
        "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc",
        ProtocolPhase::Body,
    );
}

#[test]
fn a_peer_that_stalls_between_chunks_is_abandoned_in_the_body() {
    for head in [
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n",
        "HTTP/1.1 200 OK\r\n\r\nabc",
    ] {
        assert_stall_is_bounded(head, ProtocolPhase::Body);
    }
}

/// A reader that yields one `a` per call, slowly, and never a newline.
struct Dribble(Duration);

impl Read for Dribble {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        thread::sleep(self.0);
        buffer.fill(b'a');
        Ok(buffer.len().min(1))
    }
}

#[test]
fn a_line_that_dribbles_in_is_abandoned_mid_line_at_the_deadline() {
    let mut reader = BufReader::with_capacity(1, Dribble(Duration::from_millis(10)));
    let deadline = Deadline::starting_now(Duration::from_millis(100));

    let error = read_line(
        &mut reader,
        ByteCap::of_bytes(8 * 1024),
        WireLimit::HeaderLineLength,
        &deadline,
    )
    .unwrap_err();

    assert_timeout(&error, ProtocolPhase::Header);
}

/// Every byte arrives well inside the per-read budget, so only the total can
/// end this.
#[test]
fn a_header_line_that_dribbles_over_the_wire_is_abandoned() {
    let server = LoopbackServer::start(|_| {
        (0..100).fold(Reply::send("HTTP/1.1 200 OK\r\nX-Slow: "), |reply, _| {
            reply.then_pause(Duration::from_millis(100)).then_send("a")
        })
    });
    let started = Instant::now();

    let error = transport()
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .unwrap_err();

    assert_timeout(&error, ProtocolPhase::Header);
    assert!(started.elapsed() < Duration::from_secs(9), "{error:?}");
}

/// A TLS peer that announces a 16 KiB handshake record and then sends it a byte
/// at a time, or not at all.
fn slow_handshake_peer(pause: Duration) -> TcpStream {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    thread::spawn(move || {
        let mut sent = peer.write_all(&[0x16, 0x03, 0x03, 0x40, 0x00]);
        while sent.is_ok() {
            thread::sleep(pause);
            sent = peer.write_all(&[0]);
        }
    });
    client
}

fn handshake_failure(pause: Duration, total: Duration, idle: Duration) -> NetworkError {
    let url = Url::parse("https://localhost/").unwrap();
    let deadline = Deadline::starting_now(total);
    let socket = BoundedSocket::new(slow_handshake_peer(pause), deadline, idle);
    TlsConnector::new()
        .unwrap()
        .connect(url.host(), socket, &deadline)
        .unwrap_err()
}

#[test]
fn a_dribbled_handshake_ends_when_the_total_deadline_expires() {
    let started = Instant::now();

    let error = handshake_failure(
        Duration::from_millis(20),
        Duration::from_millis(300),
        Duration::from_secs(30),
    );

    assert_timeout(&error, ProtocolPhase::Handshake);
    assert!(started.elapsed() < Duration::from_secs(5), "{error:?}");
}

#[test]
fn a_silent_handshake_ends_at_the_idle_budget() {
    let started = Instant::now();

    let error = handshake_failure(
        Duration::from_secs(30),
        Duration::from_secs(30),
        Duration::from_millis(200),
    );

    assert_timeout(&error, ProtocolPhase::Handshake);
    assert!(started.elapsed() < Duration::from_secs(10), "{error:?}");
}

/// Every byte arrives well inside the body's idle budget, so only the total
/// deadline can end this.
#[test]
fn a_body_that_dribbles_over_the_wire_is_abandoned() {
    let server = LoopbackServer::start(|_| {
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n";
        (0..40).fold(Reply::send(head), |reply, _| {
            reply.then_pause(Duration::from_millis(250)).then_send("a")
        })
    });
    let started = Instant::now();

    let error = transport()
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .unwrap_err();

    assert_timeout(&error, ProtocolPhase::Body);
    assert!(started.elapsed() < Duration::from_secs(9), "{error:?}");
}

#[test]
fn a_redirect_cycle_ends_the_chain() {
    let server = LoopbackServer::start(|request| {
        let next = if request.target() == "/a" { "/b" } else { "/a" };
        Reply::send(redirect("302 Found", next))
    });

    let error = transport()
        .execute(&HttpRequest::get(server.url("/a")), &AllowAllPolicy)
        .unwrap_err();

    assert_eq!(error, NetworkError::redirect(RedirectDefect::Cycle));
    assert_eq!(server.received().len(), 2);
}

/// A TLS server presenting the committed test-only certificate, which no root
/// signs. Reports the first byte of each connection, then handshakes.
fn self_signed_server() -> (Url, mpsc::Receiver<(u8, bool)>) {
    let certificate =
        CertificateDer::from(include_bytes!("support/tls/test-only-self-signed-cert.der").to_vec());
    let key = PrivateKeyDer::try_from(
        include_bytes!("support/tls/test-only-self-signed-key.der").to_vec(),
    )
    .unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (report, reports) = mpsc::channel();
    let config = Arc::new(config);
    thread::spawn(move || {
        for mut socket in listener.incoming().flatten() {
            let mut first = [0];
            socket.peek(&mut first).unwrap();
            let mut session = ServerConnection::new(Arc::clone(&config)).unwrap();
            while session.is_handshaking() && session.complete_io(&mut socket).is_ok() {}
            // Drain the rest so the client's alert is read before the report.
            let _ = socket.read(&mut [0; 64]);
            report.send((first[0], session.is_handshaking())).unwrap();
        }
    });
    let url = Url::parse(&format!("https://127.0.0.1:{port}/secret")).unwrap();
    (url, reports)
}

#[test]
fn an_untrusted_certificate_is_rejected_before_any_request_is_sent() {
    let (url, reports) = self_signed_server();

    let error = transport()
        .execute(&HttpRequest::get(url), &AllowAllPolicy)
        .unwrap_err();

    assert_eq!(error.phase(), ProtocolPhase::Handshake, "{error:?}");
    let NetworkError::HandshakeRejected { reason, .. } = &error else {
        panic!("expected HandshakeRejected, got {error:?}");
    };
    // Untrusted, not expired or otherwise unusable.
    assert!(reason.contains("UnknownIssuer"), "{reason}");
    let (first_byte, never_established) = reports.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first_byte, 0x16, "the client must open with a TLS record");
    assert!(never_established);
    assert!(
        reports.recv_timeout(Duration::from_millis(200)).is_err(),
        "no second, plaintext attempt"
    );
}
