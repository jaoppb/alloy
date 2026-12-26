//! Omnibox controller translating inputs into state transitions and high-level effects.

use std::borrow::Cow;

use network::Url;

use crate::domain::input::{BrowserCommand, UiEffect, UiInput};
use crate::domain::omnibox::{
    CutRequest, EditKey, EditTicket, OmniboxClassifier, OmniboxState, PastedText,
};
use clipboard::ClipboardText;

/// Coordinates omnibox state mutations and translates inputs into high-level effects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OmniboxController {
    state: OmniboxState,
    classifier: OmniboxClassifier,
}

impl OmniboxController {
    /// Create a new resting omnibox controller.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: OmniboxState::new(),
            classifier: OmniboxClassifier::default(),
        }
    }

    /// Create an omnibox controller initialised with the active page's URL.
    #[must_use]
    pub fn with_url(url: Url) -> Self {
        Self {
            state: OmniboxState::with_url(url),
            classifier: OmniboxClassifier::default(),
        }
    }

    /// Read-only reference to the inner omnibox state.
    #[must_use]
    pub const fn state(&self) -> &OmniboxState {
        &self.state
    }

    /// Whether the omnibox currently holds user focus.
    #[must_use]
    pub const fn is_focused(&self) -> bool {
        self.state.is_focused()
    }

    /// Whether the entire buffer text is currently selected.
    #[must_use]
    pub fn is_all_selected(&self) -> bool {
        self.state.is_all_selected()
    }

    /// The current text in the buffer.
    #[must_use]
    pub fn text(&self) -> Cow<'_, str> {
        self.state.text()
    }

    /// Resets the omnibox buffer with a new canonical navigation URL.
    pub fn reset_to_url(&mut self, url: &Url) {
        self.state.reset_to_url(url);
    }

    /// Takes the URL of a page that finished loading, keeping what the user is
    /// typing.
    pub fn show_loaded_url(&mut self, url: &Url) {
        self.state.show_loaded_url(url);
    }

    /// Process resolved input and translate it into a high-level effect.
    pub fn handle_input(&mut self, input: &UiInput) -> UiEffect {
        match input {
            UiInput::Command(BrowserCommand::FocusOmnibox) => self.focus(),
            UiInput::Command(BrowserCommand::SelectAll) => self.select_all(),
            UiInput::Command(BrowserCommand::Paste) => self.request_paste(),
            UiInput::Command(BrowserCommand::Copy) => self.copy_selection(),
            UiInput::Command(BrowserCommand::Cut) => self.request_cut(),
            UiInput::Command(BrowserCommand::Undo) => self.if_focused(UiEffect::Undo),
            UiInput::Command(BrowserCommand::Redo) => self.if_focused(UiEffect::Redo),
            // The rest are the page's (`UiController`).
            UiInput::Command(_) => UiEffect::None,
            UiInput::Insert(text) => self.handle_text_input(text.as_str()),
            UiInput::Edit(key) => self.handle_edit_key(*key),
        }
    }

    /// Inserts the clipboard's answer to `ticket`, if the bar is still as the
    /// user left it when asking.
    pub fn paste(&mut self, ticket: EditTicket, raw: &ClipboardText) -> UiEffect {
        let text = match PastedText::clean(raw.as_str()) {
            PastedText::Insert(text) => text,
            PastedText::Empty => return UiEffect::None,
            PastedText::TooLong => {
                tracing::warn!("the pasted text is too long for the address bar");
                return UiEffect::None;
            }
        };
        if !self.state.paste(ticket, text.as_str()) {
            return UiEffect::None;
        }
        UiEffect::ChromeDamaged
    }

    /// Removes the text of `cut`, which the clipboard has taken, if the bar is
    /// still as the user left it when cutting.
    pub fn finish_cut(&mut self, cut: &CutRequest) -> UiEffect {
        if !self.state.remove_cut(cut.ticket(), cut.text().as_str()) {
            return UiEffect::None;
        }
        UiEffect::ChromeDamaged
    }

    pub(crate) const fn state_mut(&mut self) -> &mut OmniboxState {
        &mut self.state
    }

    fn if_focused(&self, effect: UiEffect) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        effect
    }

    fn select_all(&mut self) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        self.state.select_all_by_user();
        UiEffect::ChromeDamaged
    }

    const fn request_paste(&mut self) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        UiEffect::RequestPaste(self.state.issue_ticket())
    }

    fn copy_selection(&self) -> UiEffect {
        self.selection().map_or(UiEffect::None, UiEffect::Copy)
    }

    fn request_cut(&mut self) -> UiEffect {
        let Some(text) = self.selection() else {
            return UiEffect::None;
        };
        UiEffect::Cut(CutRequest::new(self.state.issue_ticket(), text))
    }

    fn selection(&self) -> Option<ClipboardText> {
        self.state.selected_text().map(ClipboardText::new)
    }

    /// Grants focus to the omnibox and selects all existing text.
    pub fn focus(&mut self) -> UiEffect {
        self.state.focus();
        self.state.select_all();
        UiEffect::ChromeDamaged
    }

    /// Inserts typed text into the omnibox when focused.
    pub fn handle_text_input(&mut self, text: &str) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        self.state.insert_text(text);
        UiEffect::ChromeDamaged
    }

    /// Cancels editing in the omnibox, reverts to active URL, and unfocuses.
    pub fn handle_escape(&mut self) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        self.state.cancel_editing();
        UiEffect::ChromeDamaged
    }

    /// Submits the current omnibox input, classifying it into a URL or search query.
    pub fn handle_enter(&mut self) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        let classified = self.classifier.classify(&self.state.text());
        match classified {
            Ok(destination) => {
                self.state.blur();
                UiEffect::Navigate(destination.into_url())
            }
            Err(error) => {
                self.state.mark_invalid();
                UiEffect::SubmitRejected(error)
            }
        }
    }

    /// Routes logical editing/navigation keys to the omnibox when active.
    pub fn handle_edit_key(&mut self, key: EditKey) -> UiEffect {
        if !self.state.is_focused() {
            return UiEffect::None;
        }
        match key {
            EditKey::Enter => self.handle_enter(),
            EditKey::Escape => self.handle_escape(),
            EditKey::Backspace => self.execute_backspace(),
            EditKey::Delete => self.execute_delete(),
            EditKey::ArrowLeft => self.execute_move_left(),
            EditKey::ArrowRight => self.execute_move_right(),
            EditKey::Home => self.execute_move_start(),
            EditKey::End => self.execute_move_end(),
            EditKey::Move(motion) => self.edited(|state| state.move_caret(motion)),
            EditKey::Select(motion) => self.edited(|state| state.extend(motion)),
            EditKey::DeleteTo(motion) => self.edited(|state| state.delete_to(motion)),
        }
    }

    fn edited(&mut self, edit: impl FnOnce(&mut OmniboxState)) -> UiEffect {
        edit(&mut self.state);
        UiEffect::ChromeDamaged
    }

    fn execute_backspace(&mut self) -> UiEffect {
        self.state.backspace();
        UiEffect::ChromeDamaged
    }

    fn execute_delete(&mut self) -> UiEffect {
        self.state.delete();
        UiEffect::ChromeDamaged
    }

    fn execute_move_left(&mut self) -> UiEffect {
        self.state.move_left();
        UiEffect::ChromeDamaged
    }

    fn execute_move_right(&mut self) -> UiEffect {
        self.state.move_right();
        UiEffect::ChromeDamaged
    }

    fn execute_move_start(&mut self) -> UiEffect {
        self.state.move_start();
        UiEffect::ChromeDamaged
    }

    fn execute_move_end(&mut self) -> UiEffect {
        self.state.move_end();
        UiEffect::ChromeDamaged
    }
}
