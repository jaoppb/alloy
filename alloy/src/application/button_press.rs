//! [`ButtonPress`] — a press of a mouse button other than the left one,
//! carried whole to `core/ui`, which decides what it means (#372).

use window::{Modifiers, PointerButton};

/// The button pressed and the modifiers held at that moment.
#[derive(Clone, Copy, Debug)]
pub struct ButtonPress {
    button: PointerButton,
    modifiers: Modifiers,
}

impl ButtonPress {
    pub(crate) const fn new(button: PointerButton, modifiers: Modifiers) -> Self {
        Self { button, modifiers }
    }

    pub(crate) const fn button(self) -> PointerButton {
        self.button
    }

    pub(crate) const fn modifiers(self) -> Modifiers {
        self.modifiers
    }
}
