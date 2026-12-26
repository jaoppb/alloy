//! What the primary button does over a navigation button: it acts on release
//! over the button it was pressed on. The focus stays where it is.

use window::PhysicalPosition;

use crate::domain::input::{PointerGesture, PointerPhase, UiEffect, UiEffects};
use crate::domain::navigation::{ButtonAction, ButtonHighlight, NavigationButton, NavigationFacts};
use crate::domain::render_tree::{UiHitTarget, UiRenderTree};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ButtonPointer {
    /// The enabled button held down, and what it did when it was pressed.
    armed: Option<(NavigationButton, ButtonAction)>,
}

impl ButtonPointer {
    pub(super) fn press(&mut self, button: NavigationButton, facts: NavigationFacts) {
        self.armed = facts.action(button).map(|action| (button, action));
    }

    pub(super) fn follow(
        &mut self,
        tree: &UiRenderTree,
        gesture: PointerGesture,
        facts: NavigationFacts,
    ) -> UiEffects {
        match gesture.phase() {
            PointerPhase::Dragged | PointerPhase::Held => UiEffects::none(),
            PointerPhase::Cancelled => {
                self.armed = None;
                UiEffects::none()
            }
            PointerPhase::Released => self.release(tree, gesture.position(), facts),
        }
    }

    /// Nothing happens when the button stopped doing what it did when pressed,
    /// so that a page which finishes under a held stop is not reloaded.
    fn release(
        &mut self,
        tree: &UiRenderTree,
        position: PhysicalPosition,
        facts: NavigationFacts,
    ) -> UiEffects {
        let armed = self.armed.take().filter(|&(button, action)| {
            tree.hit_test(position) == Some(UiHitTarget::Button(button))
                && facts.action(button) == Some(action)
        });
        let Some((_, action)) = armed else {
            return UiEffects::none();
        };
        match action {
            ButtonAction::Back => UiEffect::GoBack,
            ButtonAction::Forward => UiEffect::GoForward,
            ButtonAction::Reload => UiEffect::Reload,
            ButtonAction::Stop => UiEffect::Stop,
        }
        .into()
    }

    /// The button under the pointer, unless the press is on something else,
    /// and the one held down while the pointer is still on it.
    pub(super) fn highlight(
        self,
        tree: &UiRenderTree,
        held: Option<UiHitTarget>,
        pointer: Option<PhysicalPosition>,
    ) -> ButtonHighlight {
        let under = match pointer.and_then(|position| tree.hit_test(position)) {
            Some(UiHitTarget::Button(button)) => Some(button),
            _ => None,
        };
        let armed = self.armed.map(|(button, _)| button);
        let hovered =
            under.filter(|&button| held.is_none_or(|target| target == UiHitTarget::Button(button)));
        let pressed = hovered.filter(|&button| armed == Some(button));
        ButtonHighlight::new(hovered, pressed)
    }
}
