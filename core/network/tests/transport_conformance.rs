//! **`ADR-0011` item 6 / `PRD-009`**: every [`HttpTransport`] adapter passes the
//! same backend-agnostic suite. `MockTransport` is the in-repo reference the
//! `no-transport` build runs; `RealHttpTransport` runs it too when
//! `real-transport` is linked.
//!
//! The hostile-response classes of `PRD-009` (a lying `Content-Length`, a bad
//! chunk, a giant header line) are pinned here through `MockTransport::parse_wire`
//! — the seam that turns a raw fixture into a response, so a malformed peer
//! fails typed instead of hanging or panicking.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use network::{
    AllowAllPolicy, Body, HeaderMap, HeaderName, HeaderValue, Hop, HttpRequest, HttpResponse,
    HttpTransport, MockTransport, NetworkError, PolicyVerdict, RedirectDefect, RequestPolicy,
    StatusCode, Url,
};

#[test]
fn the_empty_mock_transport_passes_the_conformance_suite() {
    network::conformance::run_transport_suite(&MockTransport::new());
}

#[test]
fn a_mock_transport_with_a_fixture_still_passes_the_conformance_suite() {
    let url = Url::parse("http://probe.conformance.invalid/probe").unwrap();
    let mut headers = HeaderMap::new();
    headers.set(
        HeaderName::content_type(),
        HeaderValue::from_text("text/plain; charset=utf-8").unwrap(),
    );
    let response = HttpResponse::new(StatusCode::OK, headers, Body::from_text("ok"));
    let transport = MockTransport::new().with_response(url, response);

    network::conformance::run_transport_suite(&transport);
}

fn redirect_to(location: &str) -> HttpResponse {
    let mut headers = HeaderMap::new();
    headers.set(
        HeaderName::location(),
        HeaderValue::from_text(location).unwrap(),
    );
    HttpResponse::new(StatusCode::new(302).unwrap(), headers, Body::empty())
}

#[test]
fn the_mock_transport_passes_the_redirect_rules() {
    let (origin, transport) = served_fixtures();

    network::conformance::run_transport_suite_at(&transport, &origin);
}

fn served_fixtures() -> (Url, MockTransport) {
    let origin = Url::parse("http://mock.conformance.invalid/").unwrap();
    let ok = HttpResponse::new(StatusCode::OK, HeaderMap::new(), Body::empty());
    let transport = MockTransport::new()
        .with_response(origin.join("/probe").unwrap(), ok)
        .with_response(origin.join("/redirect").unwrap(), redirect_to("/probe"));
    (origin, transport)
}

/// Honours denials but never gets an answer.
struct NeverAnswers;

impl HttpTransport for NeverAnswers {
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        policy
            .decide(request, &Hop::First)?
            .into_request(request.clone())?;
        Err(NetworkError::unreachable("nowhere:80", "never answers"))
    }
}

#[test]
#[should_panic(expected = "the origin serves GET /probe")]
fn a_transport_that_never_answers_fails_the_suite() {
    let (origin, _) = served_fixtures();

    network::conformance::run_transport_suite_at(&NeverAnswers, &origin);
}

/// Treats a `Rewrite` verdict as `Allow`.
struct IgnoresRewrite(MockTransport);

struct AsAllow<'a>(&'a dyn RequestPolicy);

impl RequestPolicy for AsAllow<'_> {
    fn decide(&self, request: &HttpRequest, hop: &Hop) -> Result<PolicyVerdict, NetworkError> {
        let verdict = self.0.decide(request, hop)?;
        if matches!(verdict, PolicyVerdict::Rewrite(_)) {
            return Ok(PolicyVerdict::Allow);
        }
        Ok(verdict)
    }
}

impl HttpTransport for IgnoresRewrite {
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        self.0.execute(request, &AsAllow(policy))
    }
}

#[test]
#[should_panic(expected = "a request rewritten to /probe must be answered")]
fn a_transport_that_ignores_a_rewrite_fails_the_suite() {
    let (origin, transport) = served_fixtures();

    network::conformance::run_transport_suite_at(&IgnoresRewrite(transport), &origin);
}

/// Refuses a redirect that leaves `https` for `http`.
struct NoDowngrade;

impl RequestPolicy for NoDowngrade {
    fn decide(&self, request: &HttpRequest, hop: &Hop) -> Result<PolicyVerdict, NetworkError> {
        let secure_origin = matches!(hop, Hop::Redirect { from } if from.scheme().is_secure());
        if secure_origin && !request.url().scheme().is_secure() {
            return Ok(PolicyVerdict::deny("downgrade"));
        }
        Ok(PolicyVerdict::Allow)
    }
}

#[test]
fn a_downgrading_redirect_is_the_policys_to_refuse() {
    let secure = Url::parse("https://example.com/").unwrap();
    let plain = Url::parse("http://example.com/").unwrap();
    let ok = HttpResponse::new(StatusCode::OK, HeaderMap::new(), Body::empty());
    let transport = MockTransport::new()
        .with_response(secure.clone(), redirect_to("http://example.com/"))
        .with_response(plain.clone(), ok);
    let request = network::HttpRequest::get(secure);

    let refused = transport.execute(&request, &NoDowngrade);
    let allowed = transport.execute(&request, &AllowAllPolicy).unwrap();

    assert_eq!(
        refused,
        Err(NetworkError::policy_denied(plain.clone(), "downgrade"))
    );
    assert_eq!(allowed.url(), Some(&plain));
}

#[test]
fn a_head_request_is_answered_without_a_body() {
    let url = Url::parse("http://probe.conformance.invalid/probe").unwrap();
    let response = HttpResponse::new(StatusCode::OK, HeaderMap::new(), Body::from_text("body"));
    let transport = MockTransport::new().with_response(url.clone(), response);

    let head = network::HttpRequest::new(network::Method::Head, url);
    let answered = transport.execute(&head, &AllowAllPolicy).unwrap();
    assert!(answered.body().is_empty(), "a HEAD answer carries no body");
}

#[test]
fn a_lying_content_length_is_a_typed_framing_error_not_a_hang() {
    // Declares 100 body bytes, sends 3. A total transport must reject this,
    // typed, well within the harness timeout — never block waiting for bytes
    // that will not come.
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc";
    let outcome = MockTransport::parse_wire(wire);
    assert!(
        matches!(
            outcome,
            Err(NetworkError::Framing { .. } | NetworkError::Malformed { .. })
        ),
        "a short body under a large Content-Length must be a typed Framing/Malformed error, got {outcome:?}"
    );
}

#[test]
fn an_invalid_chunk_size_line_is_a_typed_error() {
    let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nZZZZ\r\nabc\r\n0\r\n\r\n";
    let outcome = MockTransport::parse_wire(wire);
    assert!(
        matches!(
            outcome,
            Err(NetworkError::Framing { .. } | NetworkError::Malformed { .. })
        ),
        "a non-hex chunk size must be a typed error, got {outcome:?}"
    );
}

#[test]
fn a_switching_protocols_interim_response_is_a_typed_refusal() {
    // 101 changes the protocol underneath this parser; unlike every other
    // 1xx, it must not be skipped in search of the final status line.
    let wire =
        b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\nHTTP/1.1 200 OK\r\n\r\n";
    let outcome = MockTransport::parse_wire(wire);
    assert!(
        matches!(outcome, Err(NetworkError::Malformed { .. })),
        "a 101 response must be a typed refusal, got {outcome:?}"
    );
}

#[test]
fn a_giant_header_line_is_refused_by_the_wire_limits() {
    let mut wire = Vec::from(*b"HTTP/1.1 200 OK\r\nX-Huge: ");
    wire.extend(std::iter::repeat_n(b'a', 2 * 1024 * 1024));
    wire.extend_from_slice(b"\r\n\r\n");
    let outcome = MockTransport::parse_wire(&wire);
    assert!(
        matches!(
            outcome,
            Err(NetworkError::LimitExceeded { .. } | NetworkError::Malformed { .. })
        ),
        "a 2 MiB header line must trip the wire limits, got {:?}",
        outcome.map(|_| "unexpected Ok")
    );
}

fn follow_from(start: &str, location: &str, fixture: &str) -> Result<String, NetworkError> {
    let answer = MockTransport::parse_wire(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")?;
    let transport = MockTransport::new()
        .with_response(
            Url::parse("http://example.com/start")?,
            redirect_to(location),
        )
        .with_response(Url::parse(fixture)?, answer);
    let request = HttpRequest::get(Url::parse(start)?);
    let response = transport.execute(&request, &AllowAllPolicy::new())?;
    Ok(response.url().map(Url::to_text).unwrap_or_default())
}

#[test]
fn a_redirect_keeps_the_requested_fragment_unless_it_names_its_own() {
    let end = "http://example.com/end";
    let start = "http://example.com/start#asked";

    assert_eq!(
        follow_from(start, "/end", end).unwrap(),
        "http://example.com/end#asked"
    );
    assert_eq!(
        follow_from(start, "/end#given", end).unwrap(),
        "http://example.com/end#given"
    );
}

#[test]
fn a_redirect_to_another_fragment_of_the_same_resource_is_still_a_cycle() {
    let error = follow_from(
        "http://example.com/start",
        "/start#again",
        "http://example.com/unused",
    )
    .unwrap_err();

    assert_eq!(error, NetworkError::redirect(RedirectDefect::Cycle));
}
