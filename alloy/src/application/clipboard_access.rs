//! [`ClipboardAccess`] — the clipboard as the event loop may use it (`ADR-0019`).

use clipboard::{ClipboardError, ClipboardText};
use ui::{CutRequest, EditTicket};

/// What the clipboard answered to a request that waits for it.
#[derive(Debug)]
pub enum ClipboardReply {
    /// To [`ClipboardAccess::request_paste`].
    Paste {
        ticket: EditTicket,
        outcome: Result<ClipboardText, ClipboardError>,
    },
    /// To [`ClipboardAccess::request_cut`].
    Cut {
        cut: CutRequest,
        outcome: Result<(), ClipboardError>,
    },
}

/// The clipboard without waiting for it.
///
/// Both reading and writing wait for other programs, so no call here blocks: a
/// paste or a cut is asked for and its answer is picked up on a later pump.
pub trait ClipboardAccess {
    /// Hands `text` to the clipboard. Whether it took it is not reported.
    ///
    /// # Errors
    ///
    /// When it will not be written at all.
    fn copy(&self, text: ClipboardText) -> Result<(), ClipboardError>;

    /// Hands the text of `cut` to the clipboard and answers whether it took it.
    ///
    /// # Errors
    ///
    /// When it will not be written at all, so that no answer follows.
    fn request_cut(&self, cut: CutRequest) -> Result<(), ClipboardError>;

    /// Asks for the clipboard's text on behalf of `ticket`.
    fn request_paste(&self, ticket: EditTicket);

    /// The next answer already waiting, if any.
    fn next_reply(&self) -> Option<ClipboardReply>;
}

/// A host or a session with no clipboard: nothing is copied, nothing arrives.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoClipboard;

impl ClipboardAccess for NoClipboard {
    fn copy(&self, _text: ClipboardText) -> Result<(), ClipboardError> {
        Err(no_clipboard())
    }

    fn request_cut(&self, _cut: CutRequest) -> Result<(), ClipboardError> {
        Err(no_clipboard())
    }

    fn request_paste(&self, _ticket: EditTicket) {}

    fn next_reply(&self) -> Option<ClipboardReply> {
        None
    }
}

fn no_clipboard() -> ClipboardError {
    ClipboardError::Unavailable {
        reason: "this session has no clipboard".to_owned(),
    }
}
