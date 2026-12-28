//! Omnibox interactive state machine aggregate.

use std::borrow::Cow;

use network::Url;

use super::buffer::{CursorPosition, OmniboxBuffer};
use super::edit_gate::{EditGate, EditTicket};

/// Interactive state machine for the browser address bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OmniboxState {
    is_focused: bool,
    is_all_selected: bool,
    is_invalid: bool,
    buffer: OmniboxBuffer,
    active_url: Option<Url>,
    edits: EditGate,
}

impl OmniboxState {
    /// Create a new resting omnibox state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            is_focused: false,
            is_all_selected: false,
            is_invalid: false,
            buffer: OmniboxBuffer::new(),
            active_url: None,
            edits: EditGate::default(),
        }
    }

    /// Create an omnibox state initialised with the active page's URL.
    #[must_use]
    pub fn with_url(url: Url) -> Self {
        let buffer = OmniboxBuffer::from_text(&url.to_text());
        Self {
            is_focused: false,
            is_all_selected: false,
            is_invalid: false,
            buffer,
            active_url: Some(url),
            edits: EditGate::default(),
        }
    }

    /// Whether the omnibox input field currently holds user focus.
    #[must_use]
    pub const fn is_focused(&self) -> bool {
        self.is_focused
    }

    /// Whether the entire buffer text is currently selected.
    #[must_use]
    pub const fn is_all_selected(&self) -> bool {
        self.is_all_selected
    }

    /// Whether the last submit of the current text was rejected.
    #[must_use]
    pub const fn is_invalid(&self) -> bool {
        self.is_invalid
    }

    /// The active canonical URL of the loaded page, if any.
    #[must_use]
    pub const fn active_url(&self) -> Option<&Url> {
        self.active_url.as_ref()
    }

    /// Read-only reference to the inner text buffer.
    #[must_use]
    pub const fn buffer(&self) -> &OmniboxBuffer {
        &self.buffer
    }

    /// The current text in the buffer.
    #[must_use]
    pub fn text(&self) -> Cow<'_, str> {
        self.buffer.text()
    }

    /// The current cursor position.
    #[must_use]
    pub const fn cursor_position(&self) -> CursorPosition {
        self.buffer.cursor_position()
    }

    /// Grant focus to the omnibox.
    pub const fn focus(&mut self) {
        self.edits.close();
        self.is_focused = true;
    }

    /// Remove focus from the omnibox, clear selection and drop the rejected mark.
    pub const fn blur(&mut self) {
        self.edits.close();
        self.is_focused = false;
        self.is_all_selected = false;
        self.is_invalid = false;
    }

    /// Mark the current text as rejected, until it changes or editing ends.
    pub const fn mark_invalid(&mut self) {
        self.edits.close();
        self.is_invalid = true;
    }

    /// Select all text in the buffer.
    pub const fn select_all(&mut self) {
        self.is_all_selected = true;
    }

    /// Select all text because the user asked to, which a paste still on its
    /// way must not replace.
    pub const fn select_all_by_user(&mut self) {
        self.edits.close();
        self.select_all();
    }

    /// A ticket for a paste the user asked for now.
    pub const fn issue_ticket(&mut self) -> EditTicket {
        self.edits.issue()
    }

    /// Inserts `text` as the answer to `ticket`, replacing any selection,
    /// unless the user has touched the bar since asking. Answers whether it did.
    pub fn paste(&mut self, ticket: EditTicket, text: &str) -> bool {
        let admitted = self.edits.admits(ticket);
        if admitted {
            self.replace_selection(text);
        }
        admitted
    }

    /// Removes the text a cut put on the clipboard, if the user has not touched
    /// the bar since and that text is still the selection. Answers whether it
    /// did.
    ///
    /// The gate stays open: a paste asked for after the cut still lands.
    pub fn remove_cut(&mut self, ticket: EditTicket, text: &str) -> bool {
        let still_there = self.selected_text().as_deref() == Some(text);
        let removed = self.edits.admits(ticket) && still_there;
        if removed {
            self.replace_selection("");
        }
        removed
    }

    /// The whole text, when all of it is selected and there is any.
    #[must_use]
    pub fn selected_text(&self) -> Option<Cow<'_, str>> {
        let text = self.is_all_selected.then(|| self.buffer.text())?;
        (!text.is_empty()).then_some(text)
    }

    /// Clear text selection.
    pub const fn clear_selection(&mut self) {
        self.is_all_selected = false;
    }

    /// Insert text into the omnibox, replacing any active selection.
    pub fn insert_text(&mut self, text: &str) {
        self.edits.close();
        self.replace_selection(text);
    }

    fn replace_selection(&mut self, text: &str) {
        self.change_text(|state| {
            state.take_selection();
            state.buffer.insert_text(text);
        });
    }

    /// Backspace deletion, removing all text if selected or one char preceding caret.
    pub fn backspace(&mut self) {
        self.edits.close();
        self.change_text(|state| {
            if !state.take_selection() {
                state.buffer.backspace();
            }
        });
    }

    /// Forward delete, removing all text if selected or one char following caret.
    pub fn delete(&mut self) {
        self.edits.close();
        self.change_text(|state| {
            if !state.take_selection() {
                state.buffer.delete();
            }
        });
    }

    /// Runs `edit`, dropping the rejected mark if it changed the text.
    fn change_text(&mut self, edit: impl FnOnce(&mut Self)) {
        let before = self.buffer.text().into_owned();
        edit(self);
        self.is_invalid = self.is_invalid && self.buffer.text() == before;
    }

    /// Removes selected text, answering whether there was a selection.
    const fn take_selection(&mut self) -> bool {
        if !self.is_all_selected {
            return false;
        }
        self.buffer.clear();
        self.is_all_selected = false;
        true
    }

    /// Move cursor left, clearing selection and placing cursor at start if selected.
    pub fn move_left(&mut self) {
        self.edits.close();
        if self.is_all_selected {
            self.is_all_selected = false;
            self.buffer.move_start();
            return;
        }
        self.buffer.move_left();
    }

    /// Move cursor right, clearing selection and placing cursor at end if selected.
    pub fn move_right(&mut self) {
        self.edits.close();
        if self.is_all_selected {
            self.is_all_selected = false;
            self.buffer.move_end();
            return;
        }
        self.buffer.move_right();
    }

    /// Move cursor to the start of the buffer.
    pub fn move_start(&mut self) {
        self.edits.close();
        self.is_all_selected = false;
        self.buffer.move_start();
    }

    /// Move cursor to the end of the buffer.
    pub fn move_end(&mut self) {
        self.edits.close();
        self.is_all_selected = false;
        self.buffer.move_end();
    }

    /// Reset the buffer with the canonical URL and clear focus and selection state.
    pub fn reset_to_url(&mut self, url: &Url) {
        self.active_url = Some(url.clone());
        self.buffer.set_text(&url.to_text());
        self.blur();
    }

    /// Takes the URL of a page that finished loading (#480). A focused bar
    /// whose text was changed is left as the user has it, so that only Escape
    /// shows `url`; an untouched focused bar shows it, still selected; an
    /// unfocused bar resets to it.
    pub fn show_loaded_url(&mut self, url: &Url) {
        if !self.is_focused {
            self.reset_to_url(url);
            return;
        }
        let edited = self.is_edited();
        self.active_url = Some(url.clone());
        if edited {
            return;
        }
        self.buffer.set_text(&url.to_text());
        self.select_all();
    }

    /// Whether the text differs from the active URL's.
    fn is_edited(&self) -> bool {
        let shown = self.active_url.as_ref().map(Url::to_text);
        self.buffer.text() != shown.unwrap_or_default()
    }

    /// Revert any in-progress edits to the active page URL and clear focus.
    pub fn cancel_editing(&mut self) {
        if let Some(active_url) = self.active_url.as_ref() {
            self.buffer.set_text(&active_url.to_text());
        }
        self.blur();
    }
}
