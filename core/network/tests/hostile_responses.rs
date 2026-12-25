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

use std::io::Read;
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use network::{
    ByteCap, FramingDefect, HttpRequest, HttpTransport, MalformedPart, NetworkError, PhaseTimeouts,
    ProtocolPhase, RealHttpTransport, RedirectDefect, Url, WireLimit, WireLimits,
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
        .execute(&HttpRequest::get(server.url("/")))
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

/// A peer that sends `head` and then nothing: the exchange must end, in the
/// phase it stalled in. The error variant is deliberately not pinned (#206).
fn assert_stall_is_bounded(head: &'static str, phase: ProtocolPhase) {
    let server =
        LoopbackServer::start(move |_| Reply::send(head).then_pause(Duration::from_secs(30)));
    let started = Instant::now();

    let error = transport()
        .execute(&HttpRequest::get(server.url("/")))
        .unwrap_err();

    assert_eq!(error.phase(), phase, "{error:?}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "unbounded: {error:?}"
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
fn a_redirect_cycle_ends_the_chain() {
    let server = LoopbackServer::start(|request| {
        let next = if request.target() == "/a" { "/b" } else { "/a" };
        Reply::send(redirect("302 Found", next))
    });

    let error = transport()
        .execute(&HttpRequest::get(server.url("/a")))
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

    let error = transport().execute(&HttpRequest::get(url)).unwrap_err();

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
