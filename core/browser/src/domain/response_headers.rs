//! The headers a fetch was answered with, for the cache policy (#500).

use std::fmt;

use network::{HeaderMap, HeaderName};

/// A response's header fields.
///
/// `Debug` names no field and no value: a fetch result is logged, and headers
/// carry cookies and tokens.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ResponseHeaders(HeaderMap);

impl ResponseHeaders {
    #[must_use]
    pub const fn new(headers: HeaderMap) -> Self {
        Self(headers)
    }

    /// Whether `Cache-Control` carries `directive`, whatever its case.
    #[must_use]
    pub fn cache_control_has(&self, directive: &str) -> bool {
        let Ok(name) = HeaderName::new("cache-control") else {
            return false;
        };
        let Some(value) = self.0.get(&name) else {
            return false;
        };
        value
            .as_bytes()
            .split(|byte| *byte == b',')
            .any(|part| part.trim_ascii().eq_ignore_ascii_case(directive.as_bytes()))
    }
}

impl fmt::Debug for ResponseHeaders {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ResponseHeaders(..)")
    }
}
