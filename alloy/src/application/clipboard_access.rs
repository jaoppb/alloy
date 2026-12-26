//! [`ClipboardAccess`] — the clipboard as the event loop may use it (`ADR-0019`).

use clipboard::{ClipboardError, ClipboardText};
use ui::PasteTicket;

/// What one [`ClipboardAccess::request_paste`] came to.
#[derive(Debug)]
pub struct PasteReply {
    pub ticket: PasteTicket,
    pub outcome: Result<ClipboardText, ClipboardError>,
}

/// The clipboard without waiting for it.
///
/// A read waits for the program that owns the clipboard, so no call here blocks:
/// a paste is asked for and its answer is picked up on a later pump.
pub trait ClipboardAccess {
    /// Hands `text` to the clipboard.
    ///
    /// # Errors
    ///
    /// When it will not be written at all, so the caller must keep its copy.
    fn copy(&self, text: ClipboardText) -> Result<(), ClipboardError>;

    /// Asks for the clipboard's text on behalf of `ticket`.
    fn request_paste(&self, ticket: PasteTicket);

    /// The next answer already waiting, if any.
    fn next_paste(&self) -> Option<PasteReply>;
}

/// A host or a session with no clipboard: nothing is copied, nothing arrives.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoClipboard;

impl ClipboardAccess for NoClipboard {
    fn copy(&self, _text: ClipboardText) -> Result<(), ClipboardError> {
        Err(ClipboardError::Unavailable {
            reason: "this session has no clipboard".to_owned(),
        })
    }

    fn request_paste(&self, _ticket: PasteTicket) {}

    fn next_paste(&self) -> Option<PasteReply> {
        None
    }
}
