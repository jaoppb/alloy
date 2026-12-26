//! [`Clipboard`] — the port (`ADR-0011`).

use crate::domain::{ClipboardError, ClipboardText};

/// The system clipboard, as text.
///
/// Both calls may wait for another program, and `read_text` may wait for ever on
/// one that never answers, so neither belongs on a thread that must stay
/// responsive (`ADR-0019`). `Send`, so it can live on such a thread.
pub trait Clipboard: Send {
    /// The text on the clipboard now.
    ///
    /// # Errors
    ///
    /// [`ClipboardError::NoText`] when it is empty or not text, else why it
    /// could not be read.
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError>;

    /// Puts `text` on the clipboard, replacing what it held. On some hosts the
    /// text lasts only as long as this value and the process (`PRD-011`).
    ///
    /// # Errors
    ///
    /// Why the clipboard did not take it.
    fn write_text(&mut self, text: &ClipboardText) -> Result<(), ClipboardError>;
}
