//! [`PointerCapture`] — a primary-button press, from the press to the release.
//!
//! What was pressed receives everything that follows, wherever the pointer
//! goes: a drag that leaves the address bar, or a scrollbar's strip, stays
//! theirs. It has no clock; the caller says what time it is.

use core::time::Duration;

use window::PhysicalPosition;

use crate::domain::render_tree::UiHitTarget;

/// How often a button held down ticks, for what repeats while the pointer is
/// still.
pub const HOLD_TICK: Duration = Duration::from_millis(50);

/// What happened to a held press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    /// The pointer moved.
    Dragged,
    /// [`HOLD_TICK`] passed with the button still down.
    Held,
    /// The button came up.
    Released,
    /// The window lost the pointer; the press counts for nothing more.
    Cancelled,
}

/// One thing that happened to the press on [`Self::target`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerGesture {
    phase: PointerPhase,
    target: UiHitTarget,
    position: PhysicalPosition,
}

impl PointerGesture {
    #[must_use]
    pub const fn phase(&self) -> PointerPhase {
        self.phase
    }

    /// What was pressed, whatever is under the pointer now.
    #[must_use]
    pub const fn target(&self) -> UiHitTarget {
        self.target
    }

    /// Where the pointer was last seen, possibly outside the window.
    #[must_use]
    pub const fn position(&self) -> PhysicalPosition {
        self.position
    }
}

#[derive(Clone, Copy, Debug)]
struct Press {
    target: UiHitTarget,
    position: PhysicalPosition,
    ticked_at: Duration,
}

impl Press {
    const fn gesture(self, phase: PointerPhase) -> PointerGesture {
        PointerGesture {
            phase,
            target: self.target,
            position: self.position,
        }
    }
}

/// The press being held, if any.
#[derive(Clone, Copy, Debug, Default)]
pub struct PointerCapture {
    press: Option<Press>,
}

impl PointerCapture {
    /// A press on `target`, replacing one whose release never came. A press on
    /// nothing holds nothing.
    pub fn press(&mut self, target: Option<UiHitTarget>, position: PhysicalPosition, at: Duration) {
        self.press = target.map(|target| Press {
            target,
            position,
            ticked_at: at,
        });
    }

    #[must_use]
    pub const fn target(&self) -> Option<UiHitTarget> {
        match self.press {
            Some(press) => Some(press.target),
            None => None,
        }
    }

    pub fn drag(&mut self, position: PhysicalPosition) -> Option<PointerGesture> {
        let press = self.press.as_mut()?;
        press.position = position;
        Some(press.gesture(PointerPhase::Dragged))
    }

    /// A [`PointerPhase::Held`] once [`HOLD_TICK`] has passed since the press
    /// or the last one.
    pub fn tick(&mut self, at: Duration) -> Option<PointerGesture> {
        let press = self.press.as_mut()?;
        if at.saturating_sub(press.ticked_at) < HOLD_TICK {
            return None;
        }
        press.ticked_at = at;
        Some(press.gesture(PointerPhase::Held))
    }

    pub fn release(&mut self, position: PhysicalPosition) -> Option<PointerGesture> {
        self.drag(position)?;
        self.end(PointerPhase::Released)
    }

    pub fn cancel(&mut self) -> Option<PointerGesture> {
        self.end(PointerPhase::Cancelled)
    }

    fn end(&mut self, phase: PointerPhase) -> Option<PointerGesture> {
        self.press.take().map(|press| press.gesture(phase))
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use window::PhysicalPosition;

    use super::{HOLD_TICK, PointerCapture, PointerPhase};
    use crate::domain::render_tree::UiHitTarget;

    fn at(x: f64) -> PhysicalPosition {
        PhysicalPosition::new(x, 0.0)
    }

    fn pressed_on_the_bar() -> PointerCapture {
        let mut capture = PointerCapture::default();
        capture.press(Some(UiHitTarget::Omnibox), at(5.0), Duration::ZERO);
        capture
    }

    #[test]
    fn a_drag_and_release_outside_the_window_stay_with_what_was_pressed() {
        let mut capture = pressed_on_the_bar();

        let dragged = capture.drag(at(-40.0)).expect("held");
        let released = capture.release(at(-50.0)).expect("held");

        assert_eq!(dragged.phase(), PointerPhase::Dragged);
        assert_eq!(dragged.target(), UiHitTarget::Omnibox);
        assert_eq!(released.phase(), PointerPhase::Released);
        assert_eq!(released.position(), at(-50.0));
        assert_eq!(capture.target(), None);
    }

    #[test]
    fn a_still_pointer_ticks_once_per_interval() {
        let mut capture = pressed_on_the_bar();
        let early = HOLD_TICK.saturating_sub(Duration::from_millis(1));

        assert_eq!(capture.tick(early), None);
        let held = capture.tick(HOLD_TICK).expect("due");
        assert_eq!(held.phase(), PointerPhase::Held);
        assert_eq!(held.position(), at(5.0));
        assert_eq!(capture.tick(HOLD_TICK), None);
        assert!(capture.tick(HOLD_TICK * 2).is_some());
    }

    #[test]
    fn nothing_follows_a_cancelled_press() {
        let mut capture = pressed_on_the_bar();

        let cancelled = capture.cancel().expect("held");

        assert_eq!(cancelled.phase(), PointerPhase::Cancelled);
        assert_eq!(capture.drag(at(9.0)), None);
        assert_eq!(capture.release(at(9.0)), None);
        assert_eq!(capture.tick(HOLD_TICK), None);
    }

    #[test]
    fn a_press_on_nothing_drops_the_press_before_it() {
        let mut capture = pressed_on_the_bar();

        capture.press(None, at(1.0), Duration::ZERO);

        assert_eq!(capture.target(), None);
    }
}
