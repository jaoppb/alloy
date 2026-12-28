//! What one `pump_events` drain observed, folded so the loop decides once per
//! cycle.

use window::{ButtonState, PhysicalPosition, PointerButton, PumpStatus, WindowEvent};

use super::window_input::{OrderedInput, WindowInput};
use crate::application::button_press::ButtonPress;
use crate::application::wheel::Wheel;

/// Where the primary button is, up until an event says otherwise.
#[derive(Clone, Copy)]
struct PrimaryButton(ButtonState);

impl Default for PrimaryButton {
    fn default() -> Self {
        Self(ButtonState::Released)
    }
}

/// Back-to-back resizes count as the last one and any number of redraw requests
/// cost one repaint. Clicks, keys and commits are never coalesced: they keep
/// their arrival order, and a click lands wherever the pointer was at that moment in
/// the batch.
#[derive(Default)]
pub(super) struct PumpEvents {
    /// A window event or a background reply was seen this cycle.
    did_work: bool,
    close_requested: bool,
    needs_repaint: bool,
    pointer_position: Option<PhysicalPosition>,
    /// While the primary button is down, movement is input. Without it, it
    /// only changes where the pointer is, and leaves resizes back to back.
    primary: PrimaryButton,
    input: WindowInput,
}

impl PumpEvents {
    pub(super) fn starting_at(pointer_position: Option<PhysicalPosition>, held: bool) -> Self {
        let mut events = Self {
            pointer_position,
            ..Self::default()
        };
        if held {
            events.primary = PrimaryButton(ButtonState::Pressed);
        }
        events
    }

    pub(super) fn observe(&mut self, event: &WindowEvent) {
        self.did_work = true;
        match event {
            WindowEvent::CloseRequested => self.close_requested = true,
            WindowEvent::Resized(viewport) => self.input.resize(*viewport),
            WindowEvent::RedrawRequested => self.needs_repaint = true,
            WindowEvent::PointerMoved { position } => self.move_to(*position),
            WindowEvent::PointerButton {
                button,
                state: ButtonState::Pressed,
                modifiers,
            } => self.press(ButtonPress::new(*button, *modifiers)),
            WindowEvent::PointerButton {
                button: PointerButton::Left,
                state: ButtonState::Released,
                ..
            } => self.release(),
            WindowEvent::PointerLeft => self.leave(),
            WindowEvent::FocusLost => self.lose_pointer(),
            WindowEvent::Key(key) => self.input.push(OrderedInput::Key(key.clone())),
            WindowEvent::Scroll { delta, modifiers } => {
                let wheel = Wheel::new(*delta, *modifiers, self.pointer_position);
                self.input.push(OrderedInput::Scroll(wheel));
            }
            WindowEvent::TextCommitted(text) => {
                self.input.push(OrderedInput::Committed(text.clone()));
            }
            _ => {}
        }
    }

    /// The left button clicks; any other is the keymap's. A click before the
    /// pointer was ever seen has nowhere to land.
    fn press(&mut self, press: ButtonPress) {
        if press.button() != PointerButton::Left {
            self.input.push(OrderedInput::Button(press));
            return;
        }
        if let Some(position) = self.pointer_position {
            self.input.push(OrderedInput::Press(position, press));
            self.primary = PrimaryButton(ButtonState::Pressed);
        }
    }

    fn move_to(&mut self, position: PhysicalPosition) {
        self.pointer_position = Some(position);
        if self.is_held() {
            self.input.drag(position);
        }
    }

    /// The pointer is over nothing of ours. A held one still reports where it
    /// is, so that is kept for the release.
    const fn leave(&mut self) {
        if !self.is_held() {
            self.pointer_position = None;
        }
    }

    fn release(&mut self) {
        let position = self.pointer_position.filter(|_| self.is_held());
        self.primary = PrimaryButton::default();
        if let Some(position) = position {
            self.input.push(OrderedInput::Release(position));
        }
    }

    fn lose_pointer(&mut self) {
        if self.is_held() {
            self.primary = PrimaryButton::default();
            self.input.push(OrderedInput::PointerLost);
        }
    }

    const fn is_held(&self) -> bool {
        matches!(self.primary.0, ButtonState::Pressed)
    }

    pub(super) fn status(&self, window_status: PumpStatus) -> PumpStatus {
        if self.close_requested || window_status == PumpStatus::Exit {
            return PumpStatus::Exit;
        }
        PumpStatus::Continue
    }

    pub(super) const fn observe_reply(&mut self) {
        self.did_work = true;
    }

    /// Whether the cycle saw a window event or a background reply.
    pub(super) const fn did_work(&self) -> bool {
        self.did_work
    }

    pub(super) const fn needs_repaint(&self) -> bool {
        self.needs_repaint
    }

    pub(super) const fn pointer_position(&self) -> Option<PhysicalPosition> {
        self.pointer_position
    }

    /// What this cycle hands to `BrowserApp`.
    pub(super) fn take_input(&mut self) -> WindowInput {
        std::mem::take(&mut self.input)
    }
}
