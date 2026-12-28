//! A held press through the pump: captured, dragged, ticked and ended.
#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ui::{HOLD_TICK, UiHitTarget};
use window::{
    ButtonState, HeadlessWindowSystem, Modifiers, PhysicalPosition, PointerButton,
    RecordingPresenter, WindowEvent, WindowSystem as _,
};

use super::test_support::{FakeWeb, app_over, pump};
use crate::application::clock::Clock;
use crate::composition::initial_window_attributes;

struct ManualClock(Rc<Cell<Duration>>);

impl Clock for ManualClock {
    fn elapsed(&self) -> Duration {
        self.0.get()
    }
}

fn left(state: ButtonState) -> WindowEvent {
    WindowEvent::PointerButton {
        button: PointerButton::Left,
        state,
        modifiers: Modifiers::NONE,
    }
}

fn moved(x: f64, y: f64) -> WindowEvent {
    WindowEvent::PointerMoved {
        position: PhysicalPosition::new(x, y),
    }
}

#[test]
fn a_press_on_the_bar_is_held_until_the_release_wherever_it_happens() {
    let attributes = initial_window_attributes().unwrap();
    let mut system = HeadlessWindowSystem::new();
    system.create_window(&attributes).unwrap();
    let mut presenter = RecordingPresenter::new();
    let time = Rc::new(Cell::new(Duration::ZERO));
    let mut app = app_over(FakeWeb::new(), attributes.initial_size())
        .with_clock(Box::new(ManualClock(Rc::clone(&time))));
    pump(&mut system, &mut presenter, &mut app);

    system.schedule(moved(200.0, 20.0));
    system.schedule(left(ButtonState::Pressed));
    pump(&mut system, &mut presenter, &mut app);
    assert_eq!(app.ui.pointer_held_on(), Some(UiHitTarget::Omnibox));

    time.set(HOLD_TICK);
    system.schedule(moved(-30.0, 500.0));
    pump(&mut system, &mut presenter, &mut app);
    assert_eq!(app.ui.pointer_held_on(), Some(UiHitTarget::Omnibox));

    system.schedule(left(ButtonState::Released));
    pump(&mut system, &mut presenter, &mut app);
    assert_eq!(app.ui.pointer_held_on(), None);
}

#[test]
fn losing_the_window_lets_go_of_the_press() {
    let attributes = initial_window_attributes().unwrap();
    let mut system = HeadlessWindowSystem::new();
    system.create_window(&attributes).unwrap();
    let mut presenter = RecordingPresenter::new();
    let mut app = app_over(FakeWeb::new(), attributes.initial_size());
    pump(&mut system, &mut presenter, &mut app);

    system.schedule(moved(200.0, 20.0));
    system.schedule(left(ButtonState::Pressed));
    system.schedule(WindowEvent::FocusLost);
    pump(&mut system, &mut presenter, &mut app);

    assert_eq!(app.ui.pointer_held_on(), None);
}
