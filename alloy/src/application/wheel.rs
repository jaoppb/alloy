//! [`Wheel`] — one wheel or touchpad movement, carried whole from the loop to
//! the chrome: the loop names no key type, so what the modifiers mean is
//! `core/ui`'s to say (`ADR-0027`, #371).

use window::{Modifiers, PhysicalPosition, ScrollDelta};

/// A movement, the modifiers held, and where the pointer was.
pub struct Wheel {
    delta: ScrollDelta,
    modifiers: Modifiers,
    pointer: Option<PhysicalPosition>,
}

impl Wheel {
    pub const fn new(
        delta: ScrollDelta,
        modifiers: Modifiers,
        pointer: Option<PhysicalPosition>,
    ) -> Self {
        Self {
            delta,
            modifiers,
            pointer,
        }
    }

    pub const fn delta(&self) -> ScrollDelta {
        self.delta
    }

    pub const fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    pub const fn pointer(&self) -> Option<PhysicalPosition> {
        self.pointer
    }
}
