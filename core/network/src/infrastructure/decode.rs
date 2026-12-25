//! Turning the bytes that arrived into the [`Body`] a consumer gets.
//!
//! Two undoings, in this order and once only, inside the transport:
//!
//! 1. **`Content-Encoding`** — `gzip` and `deflate`, through
//!    [`inflate`](crate::infrastructure::inflate), every stacked layer in
//!    reverse order, each under the decoded-body ceiling so a decompression
//!    bomb stops.
//! 2. **charset**, but *only for a textual media type*
//!    ([`MediaType::is_textual`]). Running a charset decoder over a PNG would
//!    destroy it, so every other media type stays bytes — which is what Phase
//!    X's `<img>` path needs.
//!
//! `core/html` therefore always receives UTF-8 and never has to guess.

use crate::domain::body::Body;
use crate::domain::defect::DecodeDefect;
use crate::domain::error::NetworkError;
use crate::domain::header_map::{HeaderMap, HeaderName};
use crate::domain::media_type::MediaType;
use crate::infrastructure::charset;
use crate::infrastructure::inflate::{self, InflateError, OutputLimit};
use crate::infrastructure::limits::WireLimits;

/// Undo the content coding and, for text, the charset.
///
/// # Errors
///
/// [`NetworkError::Decode`] for an unimplemented coding or charset, a
/// malformed compressed stream, a failed container checksum, or a stream that
/// expands past the ceiling.
pub fn decode_payload(
    fields: &HeaderMap,
    raw: Vec<u8>,
    limits: WireLimits,
) -> Result<Body, NetworkError> {
    let decompressed = decompress(fields, raw, limits)?;
    let media_type = fields
        .text(&HeaderName::content_type())
        .and_then(|value| MediaType::parse(value).ok());
    transcode(&decompressed, media_type.as_ref())
}

/// How many codings may be stacked on one body. Real responses use one, rarely
/// two; each layer is another pass under the decoded-body ceiling.
const MAX_CODING_LAYERS: usize = 4;

/// One compression layer this engine can undo.
#[derive(Clone, Copy)]
enum ContentCoding {
    Gzip,
    Deflate,
}

impl ContentCoding {
    /// `None` for a token that applies no coding.
    fn parse(token: &str) -> Result<Option<Self>, NetworkError> {
        match token.trim().to_ascii_lowercase().as_str() {
            "" | "identity" => Ok(None),
            "gzip" | "x-gzip" => Ok(Some(Self::Gzip)),
            "deflate" => Ok(Some(Self::Deflate)),
            _ => Err(NetworkError::decode(
                DecodeDefect::UnsupportedContentEncoding,
            )),
        }
    }

    fn undo(self, bytes: &[u8], ceiling: OutputLimit) -> Result<Vec<u8>, NetworkError> {
        let decoded = match self {
            Self::Gzip => inflate::gzip_decompress_within(bytes, ceiling),
            Self::Deflate => inflate_deflate_coding(bytes, ceiling),
        };
        decoded.map_err(NetworkError::from)
    }
}

/// Undo every coding, last applied first (RFC 9110 §8.4). An empty body (a
/// `304`, a `HEAD` answer) has nothing to undo, whatever its fields say.
fn decompress(
    fields: &HeaderMap,
    raw: Vec<u8>,
    limits: WireLimits,
) -> Result<Vec<u8>, NetworkError> {
    let Some(header) = fields.text(&HeaderName::content_encoding()) else {
        return Ok(raw);
    };
    if raw.is_empty() {
        return Ok(raw);
    }
    let ceiling = OutputLimit::of_bytes(limits.decoded_body().bytes());
    coding_layers(header)?
        .into_iter()
        .rev()
        .try_fold(raw, |bytes, coding| coding.undo(&bytes, ceiling))
}

/// The codings in the order they were applied.
fn coding_layers(header: &str) -> Result<Vec<ContentCoding>, NetworkError> {
    let mut layers = Vec::new();
    for token in header.split(',') {
        layers.extend(ContentCoding::parse(token)?);
        if layers.len() > MAX_CODING_LAYERS {
            return Err(NetworkError::decode(
                DecodeDefect::UnsupportedContentEncoding,
            ));
        }
    }
    Ok(layers)
}

/// RFC 9110 names `deflate` for the zlib framing of RFC 1950, but a long tail
/// of servers sends a bare RFC 1951 stream. Only a rejected zlib header selects
/// the bare reading; a bomb or a bad checksum inside a zlib stream is the
/// answer.
fn inflate_deflate_coding(raw: &[u8], ceiling: OutputLimit) -> Result<Vec<u8>, InflateError> {
    match inflate::zlib_decompress_within(raw, ceiling) {
        Err(InflateError::MalformedZlibHeader) => inflate::inflate_within(raw, ceiling),
        outcome => outcome,
    }
}

fn transcode(bytes: &[u8], media_type: Option<&MediaType>) -> Result<Body, NetworkError> {
    let Some(media_type) = media_type else {
        return Ok(Body::from_slice(bytes));
    };
    if !media_type.is_textual() {
        return Ok(Body::from_slice(bytes));
    }
    let text = charset::decode_document(bytes, media_type.charset())?;
    Ok(Body::from_text(&text))
}
