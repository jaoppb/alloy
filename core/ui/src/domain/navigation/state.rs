//! What the buttons are told about the page, and which one the pointer is on.
//! `core/browser` is a sibling (ADR-0026): the facts are handed in.

use super::button::{ButtonAction, NavigationButton};

/// What can be done with the page. The default is nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationFacts {
    back: bool,
    forward: bool,
    third: Third,
}

/// What the third button offers, the later winning over the earlier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Third {
    #[default]
    Nothing,
    Reload,
    Stop,
}

impl NavigationFacts {
    #[must_use]
    pub const fn with_back(mut self) -> Self {
        self.back = true;
        self
    }

    #[must_use]
    pub const fn with_forward(mut self) -> Self {
        self.forward = true;
        self
    }

    #[must_use]
    pub fn with_reload(mut self) -> Self {
        self.third = self.third.max(Third::Reload);
        self
    }

    #[must_use]
    pub const fn with_loading(mut self) -> Self {
        self.third = Third::Stop;
        self
    }

    /// What a click on `button` does, or `None` when it is disabled.
    #[must_use]
    pub const fn action(self, button: NavigationButton) -> Option<ButtonAction> {
        match button {
            NavigationButton::Back if self.back => Some(ButtonAction::Back),
            NavigationButton::Forward if self.forward => Some(ButtonAction::Forward),
            NavigationButton::Reload => match self.third {
                Third::Nothing => None,
                Third::Reload => Some(ButtonAction::Reload),
                Third::Stop => Some(ButtonAction::Stop),
            },
            NavigationButton::Back | NavigationButton::Forward => None,
        }
    }
}

/// The button to draw as hovered or as held down, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonHighlight {
    hovered: Option<NavigationButton>,
    pressed: Option<NavigationButton>,
}

impl ButtonHighlight {
    #[must_use]
    pub const fn new(hovered: Option<NavigationButton>, pressed: Option<NavigationButton>) -> Self {
        Self { hovered, pressed }
    }

    #[must_use]
    pub const fn hovered(self) -> Option<NavigationButton> {
        self.hovered
    }

    #[must_use]
    pub const fn pressed(self) -> Option<NavigationButton> {
        self.pressed
    }
}
