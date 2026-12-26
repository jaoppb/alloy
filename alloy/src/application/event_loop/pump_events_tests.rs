//! The fold alone: what one drain of window events collapses to.
#![allow(clippy::unwrap_used)]

use window::{
    InputText, KeyCode, KeyEvent, KeyState, LogicalKey, PhysicalPosition, PointerButton,
    PumpStatus, SurfaceSize, WindowEvent,
};

use super::pump_events::PumpEvents;
use super::window_input::OrderedInput;

fn size(width: u32) -> SurfaceSize {
    SurfaceSize::new(width, 600).unwrap()
}

fn click() -> WindowEvent {
    WindowEvent::PointerButton {
        button: PointerButton::Left,
        pressed: true,
        modifiers: window::Modifiers::NONE,
    }
}

fn moved_to(x: f64) -> WindowEvent {
    WindowEvent::PointerMoved {
        position: PhysicalPosition::new(x, 2.0),
    }
}

fn key() -> WindowEvent {
    WindowEvent::Key(KeyEvent::new(
        LogicalKey::Unidentified,
        KeyCode::UNIDENTIFIED,
        KeyState::Pressed,
    ))
}

fn commit() -> WindowEvent {
    WindowEvent::TextCommitted(InputText::new("a").unwrap())
}

/// What the fold hands on for `batch`, one readable word per input.
fn folded(batch: &[WindowEvent]) -> Vec<String> {
    let mut events = PumpEvents::default();
    for event in batch {
        events.observe(event);
    }
    events
        .take_input()
        .into_iter()
        .map(|input| describe(&input))
        .collect()
}

fn describe(input: &OrderedInput) -> String {
    match input {
        OrderedInput::Resized(viewport) => format!("resize {}", viewport.width()),
        OrderedInput::Click(position) => format!("click {}", position.x()),
        OrderedInput::Key(_) => "key".to_owned(),
        OrderedInput::Committed(_) => "commit".to_owned(),
        OrderedInput::Scroll(_) => "scroll".to_owned(),
        OrderedInput::Button(press) => format!("button {:?}", press.button()),
    }
}

#[test]
fn keys_commits_and_clicks_keep_their_arrival_order() {
    let batch = [moved_to(1.0), key(), click(), commit(), click(), key()];

    assert_eq!(
        folded(&batch),
        ["key", "click 1", "commit", "click 1", "key"]
    );
}

#[test]
fn every_click_of_a_batch_lands_where_the_pointer_was_when_it_came() {
    let batch = [
        moved_to(1.0),
        click(),
        moved_to(9.0),
        click(),
        moved_to(5.0),
    ];

    assert_eq!(folded(&batch), ["click 1", "click 9"]);
}

#[test]
fn a_press_before_the_pointer_was_ever_seen_is_ignored() {
    assert_eq!(folded(&[click(), moved_to(3.0)]), [""; 0]);
}

#[test]
fn back_to_back_resizes_count_as_the_last_one() {
    let batch = [
        WindowEvent::Resized(size(1024)),
        moved_to(1.0),
        WindowEvent::Resized(size(640)),
        key(),
    ];

    assert_eq!(folded(&batch), ["resize 640", "key"]);
}

#[test]
fn resizes_with_input_between_them_both_keep_their_place() {
    let batch = [
        moved_to(1.0),
        WindowEvent::Resized(size(1024)),
        click(),
        WindowEvent::Resized(size(640)),
        key(),
    ];

    assert_eq!(
        folded(&batch),
        ["resize 1024", "click 1", "resize 640", "key"]
    );
}

#[test]
fn input_leaves_the_fold_once() {
    let mut events = PumpEvents::default();
    events.observe(&key());

    assert_eq!(events.take_input().into_iter().count(), 1);
    assert_eq!(events.take_input().into_iter().count(), 0);
}

#[test]
fn many_redraw_requests_are_one_repaint_and_a_close_exits() {
    let mut events = PumpEvents::default();
    events.observe(&WindowEvent::RedrawRequested);
    events.observe(&WindowEvent::RedrawRequested);
    assert!(events.needs_repaint());
    assert_eq!(events.status(PumpStatus::Continue), PumpStatus::Continue);

    events.observe(&WindowEvent::CloseRequested);

    assert_eq!(events.status(PumpStatus::Continue), PumpStatus::Exit);
}

#[test]
fn a_batch_with_no_events_did_no_work_and_a_fetch_alone_is_work() {
    let mut events = PumpEvents::default();
    assert!(!events.did_work());

    events.observe_fetch();

    assert!(events.did_work());
}
