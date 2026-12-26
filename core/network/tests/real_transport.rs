//! [`RealHttpTransport`] over a loopback server: port conformance, redirects,
//! connection pooling and content coding. Hostile input lives in
//! `hostile_responses.rs`.

#![cfg(feature = "real-transport")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::time::Duration;

use network::{
    AllowAllPolicy, Body, DecodeDefect, HeaderName, HeaderValue, Hop, HttpRequest, HttpResponse,
    HttpTransport, Method, NetworkError, PhaseTimeouts, PolicyVerdict, ProtocolPhase,
    RealHttpTransport, RedirectDefect, RedirectLimit, RequestPolicy, StatusCode, Url,
};
use support::vectors::{FOUR_LAYERS, GZIP, GZIP_THEN_ZLIB, RAW_DEFLATE, TEXT, ZLIB};
use support::{LoopbackServer, Reply, ok, redirect, response};

fn transport() -> RealHttpTransport {
    RealHttpTransport::new()
        .unwrap()
        .with_timeouts(PhaseTimeouts::FAST)
}

fn field(value: &str) -> HeaderValue {
    HeaderValue::from_text(value).unwrap()
}

/// A `GET` carrying both credentials.
fn credentialed(request: HttpRequest) -> HttpRequest {
    request
        .with_header(HeaderName::authorization(), field("Bearer secret"))
        .with_header(HeaderName::cookie(), field("session=secret"))
}

#[test]
fn the_real_transport_passes_the_conformance_suite_against_a_server() {
    let server = LoopbackServer::start(|request| {
        if request.target() == "/redirect" {
            return Reply::send(redirect("302 Found", "/probe"));
        }
        let mut wire = ok("conformance");
        if request.method() == "HEAD" {
            wire.truncate(wire.len() - "conformance".len());
        }
        Reply::send(wire)
    });

    network::conformance::run_transport_suite_at(&transport(), &server.url("/"));

    let received = server.received();
    assert!(received.iter().any(|request| request.method() == "GET"));
    assert!(received.iter().any(|request| request.method() == "HEAD"));
}

#[test]
fn the_real_transport_passes_the_conformance_suite_without_a_server() {
    network::conformance::run_transport_suite(&transport());
}

// ---- redirects --------------------------------------------------------------

/// Records every `decide` and whether it was shown credentials, and denies any
/// URL on `denied_host`.
#[derive(Default)]
struct RecordingPolicy {
    denied_host: Option<&'static str>,
    seen: Mutex<Vec<(Url, Hop)>>,
    authorized: Mutex<Vec<bool>>,
}

impl RequestPolicy for RecordingPolicy {
    fn decide(&self, request: &HttpRequest, hop: &Hop) -> Result<PolicyVerdict, NetworkError> {
        let url = request.url().clone();
        self.seen.lock().unwrap().push((url.clone(), hop.clone()));
        let authorized = request
            .headers()
            .get(&HeaderName::authorization())
            .is_some();
        self.authorized.lock().unwrap().push(authorized);
        if self.denied_host == Some(url.host().to_string().as_str()) {
            return Ok(PolicyVerdict::deny("blocked host"));
        }
        Ok(PolicyVerdict::Allow)
    }
}

#[test]
fn the_policy_is_asked_once_per_hop_and_told_where_the_hop_came_from() {
    let server = LoopbackServer::start(|request| match request.target() {
        "/a" => Reply::send(redirect("302 Found", "/b")),
        "/b" => Reply::send(redirect("301 Moved Permanently", "/c")),
        _ => Reply::send(ok("done")),
    });
    let policy = RecordingPolicy::default();

    let answer = transport()
        .execute(&HttpRequest::get(server.url("/a")), &policy)
        .unwrap();

    assert_eq!(answer.url(), Some(&server.url("/c")));
    let from = |target| Hop::Redirect {
        from: server.url(target),
    };
    assert_eq!(
        *policy.seen.lock().unwrap(),
        vec![
            (server.url("/a"), Hop::First),
            (server.url("/b"), from("/a")),
            (server.url("/c"), from("/b")),
        ]
    );
}

#[test]
fn a_cross_origin_hop_is_shown_to_the_policy_without_credentials() {
    let target = LoopbackServer::start(|_| Reply::send(ok("landed")));
    let location = target.url("/").to_text();
    let origin = LoopbackServer::start(move |_| Reply::send(redirect("302 Found", &location)));
    let policy = RecordingPolicy::default();

    transport()
        .execute(&credentialed(HttpRequest::get(origin.url("/"))), &policy)
        .unwrap();

    assert_eq!(*policy.authorized.lock().unwrap(), [true, false]);
}

#[test]
fn a_redirect_to_a_denied_host_is_denied_before_it_is_connected_to() {
    let blocked = TcpListener::bind("127.0.0.1:0").unwrap();
    blocked.set_nonblocking(true).unwrap();
    let port = blocked.local_addr().unwrap().port();
    let location = Url::parse(&format!("http://localhost:{port}/secret")).unwrap();
    let to = location.to_text();
    let origin = LoopbackServer::start(move |_| Reply::send(redirect("302 Found", &to)));
    let policy = RecordingPolicy {
        denied_host: Some("localhost"),
        ..RecordingPolicy::default()
    };

    let error = transport()
        .execute(&HttpRequest::get(origin.url("/")), &policy)
        .unwrap_err();

    assert_eq!(error, NetworkError::policy_denied(location, "blocked host"));
    let connected = blocked.accept().map(|(_, peer)| peer);
    assert_eq!(
        connected.map_err(|refused| refused.kind()).unwrap_err(),
        std::io::ErrorKind::WouldBlock
    );
}

/// A `Url` cannot hold userinfo, so no denial can print a password: such a
/// target is refused before any policy sees it.
#[test]
fn a_redirect_to_a_url_with_credentials_never_prints_them() {
    let origin = LoopbackServer::start(|_| {
        Reply::send(redirect(
            "302 Found",
            "http://user:hunter2@localhost/secret",
        ))
    });
    let policy = RecordingPolicy {
        denied_host: Some("localhost"),
        ..RecordingPolicy::default()
    };

    let error = transport()
        .execute(&HttpRequest::get(origin.url("/")), &policy)
        .unwrap_err();

    assert_eq!(
        error,
        NetworkError::redirect(RedirectDefect::LocationUnresolvable)
    );
    assert!(!error.to_string().contains("hunter2"), "{error}");
}

/// Redirect `/from` with `status` to `/to`, and answer there.
fn follow(
    status: &'static str,
    request: impl Fn(network::Url) -> HttpRequest,
) -> support::Received {
    let server = LoopbackServer::start(move |received| {
        if received.target() == "/from" {
            return Reply::send(redirect(status, "/to"));
        }
        Reply::send(ok("landed"))
    });
    let answer = transport()
        .execute(&request(server.url("/from")), &AllowAllPolicy)
        .unwrap();
    assert_eq!(answer.body().as_bytes(), b"landed");
    let received = server.received();
    let [_, followed] = received.as_slice() else {
        panic!("expected one hop, got {received:?}");
    };
    followed.clone()
}

fn post(url: network::Url) -> HttpRequest {
    HttpRequest::new(Method::Post, url).with_body(Body::from_text("payload"))
}

#[test]
fn a_301_302_or_303_turns_a_post_into_a_get_without_a_body() {
    for status in ["301 Moved Permanently", "302 Found", "303 See Other"] {
        let next = follow(status, post);
        assert_eq!(next.method(), "GET", "{status}");
        assert!(next.body().is_empty(), "{status}");
        assert_eq!(next.header("content-length"), None, "{status}");
    }
}

#[test]
fn a_307_or_308_keeps_the_method_and_the_body() {
    for status in ["307 Temporary Redirect", "308 Permanent Redirect"] {
        let next = follow(status, post);
        assert_eq!(next.method(), "POST", "{status}");
        assert_eq!(next.body(), b"payload", "{status}");
    }
}

#[test]
fn a_same_origin_redirect_keeps_the_credentials() {
    let next = follow("302 Found", |url| credentialed(HttpRequest::get(url)));
    assert_eq!(next.header("authorization"), Some("Bearer secret"));
    assert_eq!(next.header("cookie"), Some("session=secret"));
}

/// Another port and another host name are each another origin.
#[test]
fn a_cross_origin_redirect_strips_the_credentials() {
    for by_host_name in [false, true] {
        let target = LoopbackServer::bind();
        let location = if by_host_name {
            target.url_on_localhost("/landed")
        } else {
            target.url("/landed")
        };
        let target = target.serve(|_| Reply::send(ok("landed")));
        let origin =
            LoopbackServer::start(move |_| Reply::send(redirect("302 Found", &location.to_text())));

        transport()
            .execute(
                &credentialed(HttpRequest::get(origin.url("/"))),
                &AllowAllPolicy,
            )
            .unwrap();

        let sent = &target.received()[0];
        assert_eq!(sent.header("authorization"), None);
        assert_eq!(sent.header("cookie"), None);
        assert_eq!(
            origin.received()[0].header("cookie"),
            Some("session=secret")
        );
    }
}

/// `/0` redirects to `/1`, and so on for `hops` redirects.
fn chain(hops: usize) -> LoopbackServer {
    LoopbackServer::start(move |request| {
        let step: usize = request.target().trim_start_matches('/').parse().unwrap();
        if step >= hops {
            return Reply::send(ok("end"));
        }
        Reply::send(redirect(
            "302 Found",
            &format!("/{}", step.saturating_add(1)),
        ))
    })
}

fn follow_chain(hops: usize) -> Result<HttpResponse, NetworkError> {
    let server = chain(hops);
    transport()
        .with_redirect_limit(RedirectLimit::of_hops(3))
        .execute(&HttpRequest::get(server.url("/0")), &AllowAllPolicy)
}

#[test]
fn a_chain_of_exactly_the_hop_limit_is_followed() {
    assert_eq!(follow_chain(3).unwrap().status(), StatusCode::OK);
}

#[test]
fn a_chain_one_past_the_hop_limit_is_refused() {
    assert_eq!(
        follow_chain(4).unwrap_err(),
        NetworkError::redirect(RedirectDefect::LimitExceeded)
    );
}

#[test]
fn a_redirect_that_cannot_be_followed_is_named() {
    for (wire, defect) in [
        (
            response("302 Found", &[], b""),
            RedirectDefect::LocationMissing,
        ),
        (
            redirect("302 Found", "ftp://elsewhere/"),
            RedirectDefect::LocationUnresolvable,
        ),
    ] {
        let server = LoopbackServer::start(move |_| Reply::send(wire.clone()));
        let error = transport()
            .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
            .unwrap_err();
        assert_eq!(error, NetworkError::redirect(defect));
    }
}

#[test]
#[ignore = "#262"]
fn a_post_redirected_to_its_own_url_becomes_a_get() {
    let server = LoopbackServer::start(|request| {
        if request.method() == "POST" {
            return Reply::send(redirect("303 See Other", "/form"));
        }
        Reply::send(ok("thanks"))
    });

    let answer = transport()
        .execute(&post(server.url("/form")), &AllowAllPolicy)
        .unwrap();

    assert_eq!(answer.body().as_bytes(), b"thanks");
}

// ---- pooling ----------------------------------------------------------------

fn connections(server: &LoopbackServer) -> Vec<usize> {
    server
        .received()
        .iter()
        .map(support::Received::connection)
        .collect()
}

fn get_twice(server: &LoopbackServer) -> RealHttpTransport {
    let transport = transport();
    let request = HttpRequest::get(server.url("/"));
    transport.execute(&request, &AllowAllPolicy).unwrap();
    transport.execute(&request, &AllowAllPolicy).unwrap();
    transport
}

#[test]
fn a_keep_alive_connection_is_pooled_and_reused() {
    let server = LoopbackServer::start(|_| Reply::send(ok("again")));

    let transport = get_twice(&server);

    assert_eq!(connections(&server), [0, 0]);
    assert_eq!(transport.idle_connections(), 1);
}

#[test]
fn a_connection_close_response_is_not_pooled() {
    let server = LoopbackServer::start(|_| {
        Reply::send(response("200 OK", &[("Connection", "close")], b"bye")).then_close()
    });

    let transport = get_twice(&server);

    assert_eq!(connections(&server), [0, 1]);
    assert_eq!(transport.idle_connections(), 0);
}

#[test]
fn a_get_survives_a_pooled_connection_the_server_closed() {
    let server = LoopbackServer::start(|_| Reply::send(ok("fresh")).then_close());

    get_twice(&server);

    assert_eq!(connections(&server), [0, 1]);
}

/// The socket is pooled with the deadline of the exchange that opened it, which
/// the next exchange must replace.
#[test]
fn a_connection_pooled_longer_than_the_total_budget_is_still_usable() {
    let server = LoopbackServer::start(|_| Reply::send(ok("again")));
    let transport = transport();
    let request = HttpRequest::get(server.url("/"));
    transport.execute(&request, &AllowAllPolicy).unwrap();
    std::thread::sleep(PhaseTimeouts::FAST.total() + Duration::from_millis(100));

    transport.execute(&request, &AllowAllPolicy).unwrap();

    assert_eq!(connections(&server), [0, 0]);
}

#[test]
fn a_post_or_patch_never_takes_a_pooled_connection() {
    for method in [Method::Post, Method::Patch] {
        let server = LoopbackServer::start(|request| {
            if request.method() == "GET" {
                return Reply::send(ok("pooled"));
            }
            Reply::hang_up()
        });
        let transport = transport();
        transport
            .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
            .unwrap();

        let request = HttpRequest::new(method, server.url("/"));
        assert!(
            transport.execute(&request, &AllowAllPolicy).is_err(),
            "{method}"
        );

        assert_eq!(connections(&server), [0, 1], "{method} was sent once");
    }
}

#[test]
fn a_post_connection_is_pooled_for_the_next_request() {
    let server = LoopbackServer::start(|_| Reply::send(ok("done")));
    let transport = transport();

    transport
        .execute(&post(server.url("/")), &AllowAllPolicy)
        .unwrap();
    transport
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .unwrap();

    assert_eq!(connections(&server), [0, 0]);
}

/// A server whose first connection answers once and then treats `/next` with
/// `on_next`; any later connection answers it normally.
fn pooled_then(on_next: impl Fn() -> Reply + Send + Sync + 'static) -> LoopbackServer {
    LoopbackServer::start(move |request| {
        if request.connection() == 0 && request.target() == "/next" {
            return on_next();
        }
        Reply::send(ok("answered"))
    })
}

/// Pool a connection with a `GET`, then send `method` to `/next` over it.
fn over_pooled(method: Method, server: &LoopbackServer) -> Result<HttpResponse, NetworkError> {
    let transport = transport();
    transport
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .unwrap();
    transport.execute(
        &HttpRequest::new(method, server.url("/next")),
        &AllowAllPolicy,
    )
}

#[test]
fn an_idempotent_request_is_resent_when_the_pooled_socket_closes_unanswered() {
    for method in [
        Method::Get,
        Method::Head,
        Method::Options,
        Method::Trace,
        Method::Query,
        Method::Put,
        Method::Delete,
    ] {
        let server = pooled_then(Reply::hang_up);

        assert!(over_pooled(method, &server).is_ok(), "{method}");

        assert_eq!(connections(&server), [0, 0, 1], "{method}");
    }
}

/// The error of a pooled `GET` answered by `reply`, which must not be resent.
#[track_caller]
fn refused_without_reconnecting(reply: impl Fn() -> Reply + Send + Sync + 'static) -> NetworkError {
    let server = pooled_then(reply);
    let error = over_pooled(Method::Get, &server).unwrap_err();
    assert_eq!(connections(&server), [0, 0], "{error}");
    error
}

#[test]
fn a_pooled_exchange_that_times_out_is_not_resent() {
    let error =
        refused_without_reconnecting(|| Reply::default().then_pause(Duration::from_secs(3)));
    assert!(matches!(error, NetworkError::Timeout { .. }), "{error}");
    assert_eq!(error.phase(), ProtocolPhase::Header);
}

#[test]
fn a_malformed_answer_on_a_pooled_connection_is_not_resent() {
    let error = refused_without_reconnecting(|| Reply::send("nonsense\r\n\r\n"));
    assert!(matches!(error, NetworkError::Malformed { .. }), "{error}");
}

#[test]
fn an_oversized_head_on_a_pooled_connection_is_not_resent() {
    let error = refused_without_reconnecting(|| Reply::send(vec![b'a'; 64 * 1024]));
    assert!(
        matches!(error, NetworkError::LimitExceeded { .. }),
        "{error}"
    );
}

#[test]
fn a_pooled_socket_closed_after_part_of_a_head_is_not_resent() {
    for partial in ["H", "HTTP/1.1 100 Continue\r\n\r\n"] {
        refused_without_reconnecting(move || Reply::send(partial).then_close());
    }
}

/// A peer that closes with bytes of the request still unread resets the
/// connection instead of ending it.
#[test]
fn a_pooled_socket_the_peer_resets_is_replaced() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let url = Url::parse(&format!("http://{address}/")).unwrap();
    std::thread::spawn(move || {
        let (mut first, _) = listener.accept().unwrap();
        let _ = first.read(&mut [0; 1024]);
        first.write_all(&ok("first")).unwrap();
        let _ = first.read_exact(&mut [0]);
        drop(first);
        let (mut second, _) = listener.accept().unwrap();
        let _ = second.read(&mut [0; 1024]);
        second.write_all(&ok("second")).unwrap();
    });
    let transport = transport();
    transport
        .execute(&HttpRequest::get(url.clone()), &AllowAllPolicy)
        .unwrap();

    let answer = transport
        .execute(&HttpRequest::get(url), &AllowAllPolicy)
        .unwrap();

    assert_eq!(answer.body().as_bytes(), b"second");
}

/// The pool size after one exchange with a server that answers `wire`.
fn pooled_after(wire: &'static [u8]) -> usize {
    let server = LoopbackServer::start(move |_| Reply::send(wire).then_close());
    let transport = transport();
    transport
        .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
        .unwrap();
    transport.idle_connections()
}

#[test]
fn a_close_delimited_response_is_not_pooled() {
    assert_eq!(pooled_after(b"HTTP/1.1 200 OK\r\n\r\nto the end"), 0);
}

#[test]
fn an_http_1_0_response_without_keep_alive_is_not_pooled() {
    assert_eq!(
        pooled_after(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok"),
        0
    );
}

#[test]
fn an_http_1_0_response_with_keep_alive_is_pooled() {
    let wire = b"HTTP/1.0 200 OK\r\nConnection: Keep-Alive\r\nContent-Length: 2\r\n\r\nok";
    assert_eq!(pooled_after(wire), 1);
}

#[test]
fn a_chunked_http_1_1_response_is_pooled() {
    let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n";
    assert_eq!(pooled_after(wire), 1);
}

/// RFC 9112 §8 only asks for the zero-sized chunk, so the answer stands, but
/// the stream it ended with is gone.
#[test]
fn a_chunked_response_cut_off_in_its_trailer_section_is_not_pooled() {
    for wire in [
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n".as_slice(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\nX-A: 1\r\n",
    ] {
        assert_eq!(pooled_after(wire), 0, "{}", wire.escape_ascii());
    }
}

/// Six `GET`s at once, each held back long enough that none can reuse another's
/// connection.
fn fill_the_pool(transport: &RealHttpTransport, server: &LoopbackServer) {
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                transport
                    .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
                    .unwrap();
            });
        }
    });
    assert_eq!(transport.idle_connections(), 6);
}

#[test]
fn a_host_that_went_silent_costs_one_failed_request_not_one_per_idle_connection() {
    let server = LoopbackServer::start(|request| {
        if request.target() == "/next" && request.connection() < 6 {
            return Reply::default().then_pause(Duration::from_secs(5));
        }
        Reply::default()
            .then_pause(Duration::from_millis(300))
            .then_send(ok("answered"))
    });
    let transport = transport();
    fill_the_pool(&transport, &server);
    let next = HttpRequest::get(server.url("/next"));

    let first = transport.execute(&next, &AllowAllPolicy).unwrap_err();
    let second = transport.execute(&next, &AllowAllPolicy);

    assert!(matches!(first, NetworkError::Timeout { .. }), "{first}");
    assert!(second.is_ok(), "{second:?}");
}

#[test]
fn bytes_left_over_after_a_response_keep_it_out_of_the_pool() {
    assert_eq!(pooled_after(b"HTTP/1.1 204 No Content\r\n\r\nxx"), 0);
}

#[test]
fn an_unreadable_connection_value_is_taken_to_say_close() {
    let wire = b"HTTP/1.1 200 OK\r\nConnection: \xff\r\nContent-Length: 2\r\n\r\nok";
    assert_eq!(pooled_after(wire), 0);
}

#[test]
fn close_wins_over_keep_alive() {
    for wire in [
        b"HTTP/1.0 200 OK\r\nConnection: keep-alive, close\r\nContent-Length: 2\r\n\r\nok"
            .as_slice(),
        b"HTTP/1.1 200 OK\r\nConnection: keep-alive\r\nConnection: close\r\n\
         Content-Length: 2\r\n\r\nok",
    ] {
        assert_eq!(pooled_after(wire), 0, "{}", wire.escape_ascii());
    }
}

#[test]
fn an_ambiguously_framed_response_is_answered_but_not_pooled() {
    for wire in [
        b"HTTP/1.0 200 OK\r\nConnection: keep-alive\r\nTransfer-Encoding: chunked\r\n\r\n\
         2\r\nok\r\n0\r\n\r\n"
            .as_slice(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n\
         2\r\nok\r\n0\r\n\r\n",
    ] {
        let server = LoopbackServer::start(move |_| Reply::send(wire));
        let transport = transport();

        let answer = transport
            .execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
            .unwrap();

        assert_eq!(answer.body().as_bytes(), b"ok", "{}", wire.escape_ascii());
        assert_eq!(transport.idle_connections(), 0, "{}", wire.escape_ascii());
    }
}

#[test]
fn a_request_that_said_close_does_not_pool_its_connection() {
    let server = LoopbackServer::start(|_| Reply::send(ok("done")));
    let transport = transport();
    let request =
        HttpRequest::get(server.url("/")).with_header(HeaderName::connection(), field("close"));

    transport.execute(&request, &AllowAllPolicy).unwrap();

    assert_eq!(transport.idle_connections(), 0);
}

// ---- content coding ---------------------------------------------------------

fn fetch_coded(headers: &[(&str, &str)], body: &[u8]) -> Result<HttpResponse, NetworkError> {
    let wire = response("200 OK", headers, body);
    let server = LoopbackServer::start(move |_| Reply::send(wire.clone()));
    transport().execute(&HttpRequest::get(server.url("/")), &AllowAllPolicy)
}

fn coded(coding: &str, body: &[u8]) -> Result<HttpResponse, NetworkError> {
    fetch_coded(&[("Content-Encoding", coding)], body)
}

#[track_caller]
fn assert_decodes(coding: &str, body: &[u8]) {
    let answer = coded(coding, body).unwrap();
    assert_eq!(answer.body().as_bytes(), TEXT.as_bytes(), "{coding}");
}

#[track_caller]
fn assert_undecodable(outcome: Result<HttpResponse, NetworkError>, defect: DecodeDefect) {
    assert_eq!(outcome.unwrap_err(), NetworkError::decode(defect));
}

#[test]
fn every_advertised_coding_round_trips() {
    assert_decodes("gzip", GZIP);
    assert_decodes("x-gzip", GZIP);
    assert_decodes("deflate", ZLIB);
    assert_decodes("deflate", RAW_DEFLATE);
    assert_decodes("identity", TEXT.as_bytes());
}

#[test]
fn stacked_codings_are_all_undone_in_reverse_order() {
    assert_decodes("gzip, deflate", GZIP_THEN_ZLIB);
    assert_decodes("gzip, identity, deflate", GZIP_THEN_ZLIB);
    assert_decodes("gzip, deflate, gzip, deflate", FOUR_LAYERS);
    let repeated = [
        ("Content-Encoding", "gzip"),
        ("Content-Encoding", "deflate"),
    ];
    let answer = fetch_coded(&repeated, GZIP_THEN_ZLIB).unwrap();
    assert_eq!(answer.body().as_bytes(), TEXT.as_bytes());
}

/// A `304`, a `204`, a `HEAD` answer or a redirect may name the coding of a
/// body it does not carry.
#[test]
fn a_content_encoding_on_an_empty_body_is_ignored() {
    let server = LoopbackServer::start(|request| {
        let coded = [("Content-Encoding", "gzip"), ("Location", "/landed")];
        let status = match request.target() {
            "/landed" => return Reply::send(ok("landed")),
            "/cached" => "304 Not Modified",
            "/empty" => "204 No Content",
            "/moved" => "302 Found",
            _ => "200 OK",
        };
        Reply::send(response(status, &coded, b""))
    });
    let fetch = |method, target| {
        transport()
            .execute(
                &HttpRequest::new(method, server.url(target)),
                &AllowAllPolicy,
            )
            .unwrap()
    };

    assert_eq!(
        fetch(Method::Get, "/cached").status(),
        StatusCode::NOT_MODIFIED
    );
    assert!(fetch(Method::Get, "/empty").body().is_empty());
    assert!(fetch(Method::Head, "/head").body().is_empty());
    assert_eq!(fetch(Method::Get, "/moved").body().as_bytes(), b"landed");
}

#[test]
fn an_unknown_coding_anywhere_or_a_fifth_layer_is_refused() {
    let unsupported = DecodeDefect::UnsupportedContentEncoding;
    for coding in ["br", "br, gzip", "gzip, br", "gzip, gzip, gzip, gzip, gzip"] {
        assert_undecodable(coded(coding, GZIP), unsupported);
    }
}

/// `bytes` with the byte `from_end` places before the end flipped.
fn corrupted(bytes: &[u8], from_end: usize) -> Vec<u8> {
    let mut wire = bytes.to_vec();
    let index = wire.len().checked_sub(from_end).unwrap();
    *wire.get_mut(index).unwrap() ^= 0xFF;
    wire
}

#[test]
fn a_failed_container_checksum_is_named() {
    let mismatch = DecodeDefect::ChecksumMismatch;
    assert_undecodable(coded("gzip", &corrupted(GZIP, 8)), mismatch);
    assert_undecodable(coded("deflate", &corrupted(ZLIB, 1)), mismatch);
}

/// A raw DEFLATE stream of zeros one past the 64 MiB ceiling: one fixed-Huffman
/// block holding a literal and then 258-byte back-references.
fn deflate_bomb() -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    // Header fields go least significant bit first, Huffman codes most.
    bits.extend([true, true, false]);
    let code = |bits: &mut Vec<bool>, value: u32, width: u32| {
        bits.extend((0..width).rev().map(|bit| value >> bit & 1 == 1));
    };
    code(&mut bits, 0x30, 8); // literal 0
    for _ in 0..=(64 * 1024 * 1024 / 258) {
        code(&mut bits, 0xC5, 8); // length 258
        code(&mut bits, 0, 5); // distance 1
    }
    code(&mut bits, 0, 7); // end of block
    bits.chunks(8)
        .map(|byte| {
            byte.iter()
                .rev()
                .fold(0, |packed, bit| packed << 1 | u8::from(*bit))
        })
        .collect()
}

#[test]
fn a_decompression_bomb_stops_at_the_ceiling_in_every_container() {
    let raw = deflate_bomb();
    let gzip = [&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0xFF][..], &raw, &[0; 8]].concat();
    let zlib = [&[0x78, 0x9C][..], &raw, &[0; 4]].concat();
    let bomb = DecodeDefect::CompressionRatioTooHigh;
    // One thread each: a debug build takes seconds to inflate 64 MiB.
    std::thread::scope(|scope| {
        for (coding, body) in [("gzip", &gzip), ("deflate", &zlib), ("deflate", &raw)] {
            scope.spawn(move || assert_undecodable(coded(coding, body), bomb));
        }
    });
}

/// `raw` wrapped in a DEFLATE stream of stored blocks, which shrinks nothing.
fn stored(raw: &[u8]) -> Vec<u8> {
    let blocks = raw.chunks(usize::from(u16::MAX));
    let last = blocks.len().saturating_sub(1);
    let mut wire = Vec::new();
    for (index, block) in blocks.enumerate() {
        let length = u16::try_from(block.len()).unwrap();
        wire.push(u8::from(index == last));
        wire.extend(length.to_le_bytes());
        wire.extend((!length).to_le_bytes());
        wire.extend_from_slice(block);
    }
    wire
}

/// The outer layer is harmless, so only the ceiling on the second one stops it.
#[test]
fn a_stacked_bomb_stops_at_the_ceiling_in_a_later_layer() {
    assert_undecodable(
        coded("deflate, deflate", &stored(&deflate_bomb())),
        DecodeDefect::CompressionRatioTooHigh,
    );
}
