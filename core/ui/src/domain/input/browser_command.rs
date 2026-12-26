//! [`BrowserCommand`] — the closed set of actions a key chord can be bound to.

use core::fmt;
use core::str::FromStr;

use super::focus_target::FocusTarget;
use super::keymap_binding::ActionName;
use super::keymap_error::KeymapError;

/// An action a [`Keymap`](super::Keymap) binds a chord to.
///
/// A closed enum parsed from action names (epic #110 decision 15): a script
/// (#50) can only name commands Rust defines, and an unknown name is a typed
/// error at keymap load, never a surprise at key-press time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BrowserCommand {
    /// Move focus to the address bar and select its text.
    FocusOmnibox,
    /// Go to the page before in the session history.
    GoBack,
    GoForward,
    /// Fetch the page shown again.
    Reload,
    /// Stop loading the page.
    Stop,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    ScrollPageUp,
    ScrollPageDown,
    ScrollToTop,
    ScrollToBottom,
    /// Insert the clipboard's text into the address bar.
    Paste,
    /// Put the selected address on the clipboard.
    Copy,
    /// Copy the selected address and remove it.
    Cut,
    /// Select the whole address.
    SelectAll,
    /// Take back the last edit of the address.
    Undo,
    /// Make an edit taken back again.
    Redo,
}

impl BrowserCommand {
    /// Every command, for name lookup.
    const ALL: [Self; 19] = [
        Self::FocusOmnibox,
        Self::GoBack,
        Self::GoForward,
        Self::Reload,
        Self::Stop,
        Self::ScrollUp,
        Self::ScrollDown,
        Self::ScrollLeft,
        Self::ScrollRight,
        Self::ScrollPageUp,
        Self::ScrollPageDown,
        Self::ScrollToTop,
        Self::ScrollToBottom,
        Self::Paste,
        Self::Copy,
        Self::Cut,
        Self::SelectAll,
        Self::Undo,
        Self::Redo,
    ];

    /// The action name scripts use for this command.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FocusOmnibox => "focus_omnibox",
            Self::GoBack => "go_back",
            Self::GoForward => "go_forward",
            Self::Reload => "reload",
            Self::Stop => "stop",
            Self::ScrollUp => "scroll_up",
            Self::ScrollDown => "scroll_down",
            Self::ScrollLeft => "scroll_left",
            Self::ScrollRight => "scroll_right",
            Self::ScrollPageUp => "scroll_page_up",
            Self::ScrollPageDown => "scroll_page_down",
            Self::ScrollToTop => "scroll_to_top",
            Self::ScrollToBottom => "scroll_to_bottom",
            Self::Paste => "paste",
            Self::Copy => "copy",
            Self::Cut => "cut",
            Self::SelectAll => "select_all",
            Self::Undo => "undo",
            Self::Redo => "redo",
        }
    }

    /// Whether the command does anything while `focus` receives typing. Where
    /// it does not, its key edits and types as usual.
    #[must_use]
    pub const fn works_with(self, focus: FocusTarget) -> bool {
        match self {
            Self::FocusOmnibox | Self::GoBack | Self::GoForward | Self::Reload => true,
            Self::Paste | Self::Copy | Self::Cut | Self::SelectAll | Self::Undo | Self::Redo => {
                matches!(focus, FocusTarget::Omnibox)
            }
            _ => matches!(focus, FocusTarget::Content),
        }
    }

    /// Whether the command scrolls the page.
    #[must_use]
    pub const fn scrolls(self) -> bool {
        matches!(
            self,
            Self::ScrollUp
                | Self::ScrollDown
                | Self::ScrollLeft
                | Self::ScrollRight
                | Self::ScrollPageUp
                | Self::ScrollPageDown
                | Self::ScrollToTop
                | Self::ScrollToBottom
        )
    }

    /// Whether holding the key runs the command again.
    #[must_use]
    pub const fn repeats(self) -> bool {
        self.scrolls() || matches!(self, Self::Undo | Self::Redo)
    }
}

impl FromStr for BrowserCommand {
    type Err = KeymapError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|command| command.name() == name)
            .ok_or_else(|| KeymapError::UnknownAction(ActionName::from(name)))
    }
}

impl fmt::Display for BrowserCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}
