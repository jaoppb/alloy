//! [`BrowserCommand`] — the closed set of actions a key chord can be bound to.

use core::fmt;
use core::str::FromStr;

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
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    ScrollPageUp,
    ScrollPageDown,
    ScrollToTop,
    ScrollToBottom,
}

impl BrowserCommand {
    /// Every command, for name lookup.
    const ALL: [Self; 12] = [
        Self::FocusOmnibox,
        Self::GoBack,
        Self::GoForward,
        Self::Reload,
        Self::ScrollUp,
        Self::ScrollDown,
        Self::ScrollLeft,
        Self::ScrollRight,
        Self::ScrollPageUp,
        Self::ScrollPageDown,
        Self::ScrollToTop,
        Self::ScrollToBottom,
    ];

    /// The action name scripts use for this command.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FocusOmnibox => "focus_omnibox",
            Self::GoBack => "go_back",
            Self::GoForward => "go_forward",
            Self::Reload => "reload",
            Self::ScrollUp => "scroll_up",
            Self::ScrollDown => "scroll_down",
            Self::ScrollLeft => "scroll_left",
            Self::ScrollRight => "scroll_right",
            Self::ScrollPageUp => "scroll_page_up",
            Self::ScrollPageDown => "scroll_page_down",
            Self::ScrollToTop => "scroll_to_top",
            Self::ScrollToBottom => "scroll_to_bottom",
        }
    }

    /// Whether the command works only while the page has focus, so that with
    /// the address bar focused its key edits and types as usual.
    #[must_use]
    pub const fn needs_page_focus(self) -> bool {
        !matches!(
            self,
            Self::FocusOmnibox | Self::GoBack | Self::GoForward | Self::Reload
        )
    }

    /// Whether holding the key runs the command again.
    #[must_use]
    pub const fn repeats(self) -> bool {
        self.needs_page_focus()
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
