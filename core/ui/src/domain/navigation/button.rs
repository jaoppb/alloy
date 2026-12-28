//! The buttons, and what a click on one asks for.

/// A button of the chrome, in the order they stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationButton {
    Back,
    Forward,
    /// Stop while something loads.
    Reload,
}

impl NavigationButton {
    pub const ALL: [Self; 3] = [Self::Back, Self::Forward, Self::Reload];
}

/// What a button does when clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Back,
    Forward,
    Reload,
    Stop,
}
