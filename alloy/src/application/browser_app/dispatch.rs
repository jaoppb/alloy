//! How [`BrowserApp`] applies the window input one loop cycle folded
//! (`ADR-0019`, #115): the loop pumps, folds and dispatches here.

use graphics::{FontProvider, RenderBackend};

use super::BrowserApp;
use crate::application::event_loop::{OrderedInput, WindowInput};
use crate::application::ports::{FetchExecutor, IdlePause};

impl<F, X, W, B> BrowserApp<F, X, W, B>
where
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    /// Applies the folded window input, one input at a time in the order it
    /// arrived.
    pub(crate) fn apply_input(&mut self, input: WindowInput) {
        for next in input {
            match next {
                OrderedInput::Resized(viewport) => self.resize(viewport),
                OrderedInput::Press(position, press) => self.handle_press(position, press),
                OrderedInput::Drag(position) => self.drag_pointer(position),
                OrderedInput::Release(position) => self.release_pointer(position),
                OrderedInput::PointerLost => self.lose_pointer(),
                OrderedInput::Button(press) => self.handle_button(press),
                OrderedInput::Key(key) => self.handle_key(&key),
                OrderedInput::Committed(text) => self.handle_text_committed(text),
                OrderedInput::Scroll(wheel) => self.handle_wheel(&wheel),
            }
        }
    }
}
