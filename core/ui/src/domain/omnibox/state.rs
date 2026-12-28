//! Omnibox interactive state machine aggregate.

use core::ops::Range;
use std::borrow::Cow;

use graphics::Au;
use network::Url;

use super::buffer::{CursorPosition, OmniboxBuffer};
use super::edit_gate::{EditGate, EditTicket};
use super::text_edit::{EditJournal, EditKind, Snapshot, TextEdit};
use super::{Motion, text_units};

/// Interactive state machine for the browser address bar.
///
/// The selection runs from the anchor to the caret, which is the buffer's
/// cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OmniboxState {
    is_focused: bool,
    anchor: Option<usize>,
    is_invalid: bool,
    buffer: OmniboxBuffer,
    active_url: Option<Url>,
    edits: EditGate,
    /// Grows whenever the caret is placed by hand.
    run: u64,
    /// How far the text is scrolled out of the box to the left.
    scroll: Au,
    journal: EditJournal,
}

impl OmniboxState {
    /// Create a new resting omnibox state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an omnibox state initialised with the active page's URL.
    #[must_use]
    pub fn with_url(url: Url) -> Self {
        Self {
            buffer: OmniboxBuffer::from_text(&url.to_text()),
            active_url: Some(url),
            ..Self::default()
        }
    }

    /// Whether the omnibox input field currently holds user focus.
    #[must_use]
    pub const fn is_focused(&self) -> bool {
        self.is_focused
    }

    /// Whether the entire buffer text is currently selected.
    #[must_use]
    pub fn is_all_selected(&self) -> bool {
        self.selection()
            .is_some_and(|range| range == (0..self.buffer.len()))
    }

    /// The selected bytes; empty when the anchor is at the caret, `None`
    /// without an anchor.
    #[must_use]
    pub fn selection(&self) -> Option<Range<usize>> {
        let caret = self.caret();
        self.anchor
            .map(|anchor| anchor.min(caret)..anchor.max(caret))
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

    const fn caret(&self) -> usize {
        self.buffer.cursor_position().byte_offset()
    }

    /// How far the text is scrolled out of the box to the left.
    #[must_use]
    pub const fn scroll(&self) -> Au {
        self.scroll
    }

    pub const fn set_scroll(&mut self, scroll: Au) {
        self.scroll = scroll;
    }

    /// Changes whenever the text, the caret, the selection or the focus is
    /// set.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.edits.revision()
    }

    /// Hands over what the undo history is owed.
    pub fn take_journal(&mut self) -> EditJournal {
        std::mem::take(&mut self.journal)
    }

    /// Grant focus to the omnibox.
    pub const fn focus(&mut self) {
        self.edits.close();
        self.is_focused = true;
    }

    /// Remove focus from the omnibox, clear selection, drop the rejected mark
    /// and end the undo history.
    pub fn blur(&mut self) {
        self.edits.close();
        self.is_focused = false;
        self.anchor = None;
        self.is_invalid = false;
        self.scroll = Au::ZERO;
        self.journal.end();
    }

    /// Mark the current text as rejected, until it changes or editing ends.
    pub const fn mark_invalid(&mut self) {
        self.edits.close();
        self.is_invalid = true;
    }

    /// Select all text with the caret at its start, so that the start shows.
    pub fn select_all(&mut self) {
        self.set_selection(self.buffer.len(), 0);
    }

    /// Select all text because the user asked to, which a paste still on its
    /// way must not replace. The caret goes to the end.
    pub fn select_all_by_user(&mut self) {
        self.select(0, self.buffer.len());
    }

    /// Selects from `anchor` to `caret`, as a mouse does.
    pub fn select(&mut self, anchor: usize, caret: usize) {
        self.edits.close();
        self.run = self.run.saturating_add(1);
        self.set_selection(anchor, caret);
    }

    /// A place kept from before the text changed (a drag that outlives a page
    /// load) is brought back inside it.
    fn set_selection(&mut self, anchor: usize, caret: usize) {
        let text = self.buffer.text();
        let inside = |offset: usize| {
            let offset = offset.min(text.len());
            (0..=offset)
                .rev()
                .find(|&at| text.is_char_boundary(at))
                .unwrap_or(0)
        };
        let (anchor, caret) = (inside(anchor), inside(caret));
        self.anchor = Some(anchor);
        self.buffer.move_to(CursorPosition::new(caret));
    }

    /// Puts the caret at `offset` with nothing selected.
    pub fn place_caret(&mut self, offset: usize) {
        self.select(offset, offset);
        self.anchor = None;
    }

    /// Moves the caret to `offset`, selecting from where the selection began.
    pub fn extend_to(&mut self, offset: usize) {
        let anchor = self.anchor.unwrap_or_else(|| self.caret());
        self.select(anchor, offset);
    }

    /// The word, or run of punctuation, at `offset`.
    #[must_use]
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        text_units::word_at(&self.buffer.text(), offset)
    }

    /// Moves the caret one character or further. Left and Right only collapse
    /// a selection, to its own end of that side.
    pub fn move_caret(&mut self, motion: Motion) {
        let selected = self.selection().filter(|range| !range.is_empty());
        let destination = match (motion, selected) {
            (Motion::Left, Some(range)) => range.start,
            (Motion::Right, Some(range)) => range.end,
            _ => motion.destination(&self.buffer.text(), self.caret()),
        };
        self.place_caret(destination);
    }

    /// Moves the caret and extends the selection with it.
    pub fn extend(&mut self, motion: Motion) {
        let destination = motion.destination(&self.buffer.text(), self.caret());
        self.extend_to(destination);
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
            self.replace_selected_or_at_caret(text, EditKind::Whole);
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
            self.replace_selected_or_at_caret("", EditKind::Whole);
        }
        removed
    }

    /// The selected text, when there is any.
    #[must_use]
    pub fn selected_text(&self) -> Option<Cow<'_, str>> {
        let range = self.selection().filter(|range| !range.is_empty())?;
        match self.buffer.text() {
            Cow::Borrowed(text) => text.get(range).map(Cow::Borrowed),
            Cow::Owned(text) => text.get(range).map(|part| Cow::Owned(part.to_owned())),
        }
    }

    /// Clear text selection.
    pub const fn clear_selection(&mut self) {
        self.anchor = None;
    }

    /// Insert text into the omnibox, replacing any active selection.
    pub fn insert_text(&mut self, text: &str) {
        self.edits.close();
        self.replace_selected_or_at_caret(text, EditKind::Typing);
    }

    fn replace_selected_or_at_caret(&mut self, text: &str, kind: EditKind) {
        let caret = self.caret();
        let range = self.selection().unwrap_or(caret..caret);
        self.change(range, text, kind);
    }

    /// Backspace: the selection, else what precedes the caret.
    pub fn backspace(&mut self) {
        let start = text_units::backspace_start(&self.buffer.text(), self.caret());
        self.erase_selection_or(start..self.caret(), EditKind::Erasing);
    }

    /// Forward delete: the selection, else the character after the caret.
    pub fn delete(&mut self) {
        let end = text_units::next_grapheme(&self.buffer.text(), self.caret());
        self.erase_selection_or(self.caret()..end, EditKind::Erasing);
    }

    /// Deletes the selection, else from the caret to where `motion` goes.
    pub fn delete_to(&mut self, motion: Motion) {
        let caret = self.caret();
        let destination = motion.destination(&self.buffer.text(), caret);
        let range = caret.min(destination)..caret.max(destination);
        self.erase_selection_or(range, EditKind::Whole);
    }

    fn erase_selection_or(&mut self, range: Range<usize>, kind: EditKind) {
        self.edits.close();
        let selected = self.selection().filter(|selected| !selected.is_empty());
        let Some(selected) = selected else {
            return self.change(range, "", kind);
        };
        self.change(selected, "", EditKind::Whole);
    }

    /// The one way the user changes the text: it is remembered for undo, and a
    /// changed text is no longer the rejected one.
    fn change(&mut self, range: Range<usize>, text: &str, kind: EditKind) {
        let before = self.snapshot();
        self.buffer.replace(range, text);
        self.anchor = None;
        let after = self.snapshot();
        if before.text == after.text {
            return;
        }
        self.is_invalid = false;
        self.edits.touch();
        self.journal.record(TextEdit {
            kind,
            run: self.run,
            before,
            after,
        });
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.buffer.text().into_owned(),
            anchor: self.anchor,
            caret: self.caret(),
        }
    }

    /// Puts the bar back as it was before `edit`.
    pub fn revert(&mut self, edit: &TextEdit) {
        self.restore(&edit.before);
    }

    /// Makes `edit` again.
    pub fn apply(&mut self, edit: &TextEdit) {
        self.restore(&edit.after);
    }

    fn restore(&mut self, snapshot: &Snapshot) {
        self.edits.close();
        self.run = self.run.saturating_add(1);
        self.is_invalid = self.is_invalid && self.buffer.text() == snapshot.text;
        self.buffer.set_text(&snapshot.text);
        self.buffer.move_to(CursorPosition::new(snapshot.caret));
        self.anchor = snapshot.anchor;
    }

    /// Move cursor left, or to the start of a selection.
    pub fn move_left(&mut self) {
        self.move_caret(Motion::Left);
    }

    /// Move cursor right, or to the end of a selection.
    pub fn move_right(&mut self) {
        self.move_caret(Motion::Right);
    }

    /// Move cursor to the start of the buffer.
    pub fn move_start(&mut self) {
        self.move_caret(Motion::Start);
    }

    /// Move cursor to the end of the buffer.
    pub fn move_end(&mut self) {
        self.move_caret(Motion::End);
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
        self.edits.touch();
        self.journal.end();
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
