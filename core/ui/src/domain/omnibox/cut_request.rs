//! [`CutRequest`] — a cut waiting for the clipboard to take its text (#521).

use clipboard::ClipboardText;

use super::edit_gate::EditTicket;

/// The text to write, and the ticket its removal from the address bar needs.
///
/// Writing to the clipboard can fail after it was asked for, so the address
/// keeps the text until the answer comes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutRequest {
    ticket: EditTicket,
    text: ClipboardText,
}

impl CutRequest {
    #[must_use]
    pub const fn new(ticket: EditTicket, text: ClipboardText) -> Self {
        Self { ticket, text }
    }

    #[must_use]
    pub const fn ticket(&self) -> EditTicket {
        self.ticket
    }

    #[must_use]
    pub const fn text(&self) -> &ClipboardText {
        &self.text
    }
}
