//! [`ClipboardText`] — text on its way to or from the clipboard.

use core::fmt;

/// Text exactly as the clipboard holds it: untrusted, unbounded and possibly
/// private.
///
/// Its `Debug` shows nothing of it, not even how long it is, so that an effect
/// or a message carrying one can be logged.
#[derive(Clone, PartialEq, Eq)]
pub struct ClipboardText(String);

impl ClipboardText {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ClipboardText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ClipboardText(..)")
    }
}
