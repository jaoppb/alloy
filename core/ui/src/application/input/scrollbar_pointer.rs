//! What the primary button does over a scrollbar: the press, and what a held
//! one does as it moves or waits. The focus stays where it is.

use graphics::Au;
use region::ScrollAxis;
use window::PhysicalPosition;

use crate::domain::input::{PointerGesture, PointerPhase, UiEffect, UiEffects};
use crate::domain::render_tree::{UiHitTarget, UiRenderTree};
use crate::domain::scrollbar::{BarAction, BarHighlight, ScrollbarPress};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ScrollbarPointer {
    press: Option<ScrollbarPress>,
}

impl ScrollbarPointer {
    pub(super) fn press(&mut self, tree: &UiRenderTree, position: PhysicalPosition) -> UiEffects {
        let begun = tree
            .scrollbars()
            .zip(tree.content_point(position))
            .and_then(|(bars, at)| ScrollbarPress::begin(&bars, at));
        self.press = begun.map(|(press, _)| press);
        effects_of(begun.and_then(|(_, action)| action))
    }

    pub(super) fn follow(&mut self, tree: &UiRenderTree, gesture: PointerGesture) -> UiEffects {
        let at = tree.content_point(gesture.position());
        let held = self.press.as_mut().zip(tree.scrollbars()).zip(at);
        let action = held.and_then(|((press, bars), at)| match gesture.phase() {
            PointerPhase::Dragged => press.dragged(&bars, at),
            PointerPhase::Held => press.ticked(&bars, at),
            PointerPhase::Released | PointerPhase::Cancelled => None,
        });
        if matches!(
            gesture.phase(),
            PointerPhase::Released | PointerPhase::Cancelled
        ) {
            self.press = None;
        }
        effects_of(action)
    }

    /// The part under the pointer, unless the button is held on something
    /// else, and the part held down.
    pub(super) fn highlight(
        &self,
        tree: &UiRenderTree,
        held: Option<UiHitTarget>,
        pointer: Option<PhysicalPosition>,
    ) -> BarHighlight {
        let free = matches!(held, None | Some(UiHitTarget::Scrollbar));
        let at = pointer
            .filter(|_| free)
            .and_then(|position| tree.content_point(position));
        let hovered = tree
            .scrollbars()
            .zip(at)
            .and_then(|(bars, at)| bars.spot_at(at));
        let pressed = self.press.map(|press| press.spot());
        BarHighlight::new(hovered, pressed)
    }
}

fn effects_of(action: Option<BarAction>) -> UiEffects {
    let Some(action) = action else {
        return UiEffects::none();
    };
    match action {
        BarAction::ScrollTo { axis, offset } => UiEffect::ScrollTo { axis, offset }.into(),
        BarAction::ScrollBy {
            axis: ScrollAxis::Horizontal,
            distance,
        } => UiEffect::ScrollBy {
            x: distance,
            y: Au::ZERO,
        }
        .into(),
        BarAction::ScrollBy {
            axis: ScrollAxis::Vertical,
            distance,
        } => UiEffect::ScrollBy {
            x: Au::ZERO,
            y: distance,
        }
        .into(),
    }
}
