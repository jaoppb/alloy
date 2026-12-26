//! [`ClipboardError`] — why the clipboard did not do what was asked.

/// The one error of the port. `reason` is the adapter's description and never
/// repeats clipboard contents.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ClipboardError {
    /// The clipboard is empty or holds something that is not text.
    #[error("the clipboard holds no text")]
    NoText,
    /// There is no clipboard to reach.
    #[error("no clipboard is available: {reason}")]
    Unavailable { reason: String },
    /// The clipboard is there and the operation failed.
    #[error("the clipboard operation failed: {reason}")]
    Failed { reason: String },
}
