//! Reading one complete HTTP/1.1 response off a reader.
//!
//! The composition point: head, framing, body, content coding, charset. It is
//! generic over any `BufRead`, not a socket, so the same code path serves the
//! real transport, `MockTransport::with_wire_response`, and every hostile
//! fixture in `core/network/tests/hostile_responses.rs` — statically
//! dispatched, so no `dyn` trait object sits on this hot path.

use std::io::BufRead;

use crate::domain::error::NetworkError;
use crate::domain::header_map::{HeaderMap, HeaderName};
use crate::domain::method::Method;
use crate::domain::response::HttpResponse;
use crate::domain::version::HttpVersion;
use crate::infrastructure::deadline::Deadline;
use crate::infrastructure::decode::decode_payload;
use crate::infrastructure::http1::framing::{StreamState, framing_of, read_body};
use crate::infrastructure::http1::message::{ResponseHead, read_head};
use crate::infrastructure::limits::WireLimits;

/// What one exchange leaves of its connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionPersistence {
    /// Another request may follow on it.
    KeepAlive,
    /// It is spent, or cannot be trusted to carry another exchange.
    Close,
}

/// Read a status line, a field section and a body, and hand back a decoded
/// response.
///
/// # Errors
///
/// Every failure class of this port: [`NetworkError::Malformed`],
/// [`NetworkError::Framing`], [`NetworkError::LimitExceeded`],
/// [`NetworkError::Decode`], [`NetworkError::Timeout`],
/// [`NetworkError::Transport`].
pub fn read_response<R: BufRead>(
    reader: &mut R,
    method: Method,
    limits: WireLimits,
    deadline: &Deadline,
) -> Result<HttpResponse, NetworkError> {
    read_exchange(reader, method, limits, deadline).map(|(response, _)| response)
}

/// [`read_response`], also saying whether the connection may be used again.
///
/// # Errors
///
/// As [`read_response`].
pub fn read_exchange<R: BufRead>(
    reader: &mut R,
    method: Method,
    limits: WireLimits,
    deadline: &Deadline,
) -> Result<(HttpResponse, ConnectionPersistence), NetworkError> {
    let head = read_head(reader, limits, deadline)?;
    finish_exchange(reader, head, method, limits, deadline)
}

/// The rest of [`read_exchange`], once the head is in: a socket owner gives the
/// body its own idle budget between the two.
///
/// # Errors
///
/// As [`read_response`].
pub fn finish_exchange<R: BufRead>(
    reader: &mut R,
    head: ResponseHead,
    method: Method,
    limits: WireLimits,
    deadline: &Deadline,
) -> Result<(HttpResponse, ConnectionPersistence), NetworkError> {
    let framing = framing_of(head.status, method, &head.fields, limits)?;
    let (raw, stream) = read_body(reader, framing, limits, deadline)?;
    let persistence = persistence_of(&head, stream);
    let body = decode_payload(&head.fields, raw, limits)?;
    let response = HttpResponse::new(head.status, head.fields, body);
    Ok((response, persistence))
}

/// HTTP/1.1 stays open unless the peer says `close`; HTTP/1.0 closes unless it
/// says `keep-alive` (RFC 9112 §9.3). A body that ran to the end of the stream
/// has used the connection up.
fn persistence_of(head: &ResponseHead, stream: StreamState) -> ConnectionPersistence {
    let agreed = match head.version {
        HttpVersion::Http11 => true,
        HttpVersion::Http10 => names_option(&head.fields, "keep-alive"),
    };
    if !agreed
        || asks_to_close(&head.fields)
        || stream == StreamState::Ended
        || is_ambiguously_framed(head)
    {
        return ConnectionPersistence::Close;
    }
    ConnectionPersistence::KeepAlive
}

/// `Transfer-Encoding` from an HTTP/1.0 peer, or beside a `Content-Length`: the
/// two ends may disagree on where the body stopped (RFC 9112 §6.1, §6.3).
fn is_ambiguously_framed(head: &ResponseHead) -> bool {
    if head.fields.get(&HeaderName::transfer_encoding()).is_none() {
        return false;
    }
    head.version == HttpVersion::Http10 || head.fields.get(&HeaderName::content_length()).is_some()
}

/// Whether a message's `Connection` field says `close`. A value that is not
/// text is taken to say it.
#[must_use]
pub fn asks_to_close(fields: &HeaderMap) -> bool {
    let unreadable = fields
        .get(&HeaderName::connection())
        .is_some_and(|value| value.as_str().is_none());
    unreadable || names_option(fields, "close")
}

fn names_option(fields: &HeaderMap, option: &str) -> bool {
    fields.text(&HeaderName::connection()).is_some_and(|text| {
        text.split(',')
            .any(|token| token.trim().eq_ignore_ascii_case(option))
    })
}
