//! [`Fragment`] — the part of an address after `#`.

use core::fmt;

use crate::domain::target::percent_decode_lenient;

/// A URL fragment as it was written, without its `#`.
///
/// It names a place inside a
/// resource and never travels on the wire, so it is not validated. Boxed so that
/// a `Url` stays small enough to sit in an error by value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fragment(Box<str>);

impl Fragment {
    pub(crate) fn new(text: &str) -> Self {
        Self(text.into())
    }

    /// The fragment as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The fragment percent-decoded, with invalid UTF-8 replaced.
    #[must_use]
    pub fn decoded(&self) -> String {
        String::from_utf8_lossy(&percent_decode_lenient(self.0.as_bytes())).into_owned()
    }
}

impl fmt::Display for Fragment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
