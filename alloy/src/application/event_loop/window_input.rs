//! [`WindowInput`] — the window input one drain hands to `BrowserApp`, in the
//! order it applies.

use window::{InputText, KeyEvent, PhysicalPosition, SurfaceSize};

use crate::application::button_press::ButtonPress;
use crate::application::wheel::Wheel;

/// One input whose place among the others matters. A key press and an
/// input-method commit are carried whole: the chrome's router decides what each
/// means (`ADR-0027`).
pub enum OrderedInput {
    Resized(SurfaceSize),
    /// A primary-button press, where the pointer was at that moment.
    Press(PhysicalPosition, ButtonPress),
    /// The pointer moved with the primary button down.
    Drag(PhysicalPosition),
    /// The primary button came up.
    Release(PhysicalPosition),
    /// The window lost the pointer while the primary button was down.
    PointerLost,
    /// A press of any other button.
    Button(ButtonPress),
    Key(KeyEvent),
    Committed(InputText),
    Scroll(Wheel),
}

/// The inputs of one cycle in arrival order. Only resizes, and only drags, with
/// nothing between them coalesce, so that every other input meets the viewport it happened in
/// (#480).
#[derive(Default)]
pub struct WindowInput {
    ordered: Vec<OrderedInput>,
}

impl WindowInput {
    pub(super) fn push(&mut self, input: OrderedInput) {
        self.ordered.push(input);
    }

    pub(super) fn drag(&mut self, position: PhysicalPosition) {
        self.ordered
            .pop_if(|input| matches!(input, OrderedInput::Drag(_)));
        self.push(OrderedInput::Drag(position));
    }

    pub(super) fn resize(&mut self, viewport: SurfaceSize) {
        self.ordered
            .pop_if(|input| matches!(input, OrderedInput::Resized(_)));
        self.push(OrderedInput::Resized(viewport));
    }
}

impl IntoIterator for WindowInput {
    type Item = OrderedInput;
    type IntoIter = std::vec::IntoIter<OrderedInput>;

    fn into_iter(self) -> Self::IntoIter {
        self.ordered.into_iter()
    }
}
