//! How far each key and wheel notch scrolls (#371).

use graphics::{Au, Px};
use window::{Modifiers, ScrollDelta, ScrollMovement};

use crate::domain::input::{BrowserCommand, UiEffect};

/// One press of an arrow key.
const ARROW_STEP_PIXELS: i32 = 40;
/// One wheel line.
const WHEEL_LINE_PIXELS: f64 = 100.0;
/// What a page step keeps in view, and the least it moves.
const PAGE_OVERLAP_PIXELS: i32 = 40;

/// What `command` scrolls in a page viewport `height` tall, or
/// [`UiEffect::None`] for a command that scrolls nothing.
pub(super) fn command_scroll(command: BrowserCommand, height: Au) -> UiEffect {
    let arrow = pixels(ARROW_STEP_PIXELS);
    let overlap = pixels(PAGE_OVERLAP_PIXELS);
    let page = height.saturating_sub(overlap).larger(overlap);
    let back = |distance: Au| Au::ZERO.saturating_sub(distance);
    match command {
        BrowserCommand::ScrollUp => vertical(back(arrow)),
        BrowserCommand::ScrollDown => vertical(arrow),
        BrowserCommand::ScrollLeft => horizontal(back(arrow)),
        BrowserCommand::ScrollRight => horizontal(arrow),
        BrowserCommand::ScrollPageUp => vertical(back(page)),
        BrowserCommand::ScrollPageDown => vertical(page),
        BrowserCommand::ScrollToTop => UiEffect::ScrollToTop,
        BrowserCommand::ScrollToBottom => UiEffect::ScrollToBottom,
        BrowserCommand::FocusOmnibox
        | BrowserCommand::GoBack
        | BrowserCommand::GoForward
        | BrowserCommand::Reload
        | BrowserCommand::Paste
        | BrowserCommand::Copy
        | BrowserCommand::Cut
        | BrowserCommand::SelectAll
        | BrowserCommand::Undo
        | BrowserCommand::Redo => UiEffect::None,
    }
}

/// What a wheel or touchpad movement scrolls. Ctrl and Super are kept for zoom;
/// Shift turns a vertical movement sideways.
pub(super) fn wheel_scroll(delta: ScrollDelta, modifiers: Modifiers) -> UiEffect {
    if modifiers.control() || modifiers.super_key() {
        return UiEffect::None;
    }
    let (x, y) = in_pixels(delta);
    let (x, y) = if modifiers.shift() && x == 0.0 {
        (y, x)
    } else {
        (x, y)
    };
    let (x, y) = (distance(x), distance(y));
    if x.is_zero() && y.is_zero() {
        return UiEffect::None;
    }
    UiEffect::ScrollBy { x, y }
}

fn in_pixels(delta: ScrollDelta) -> (f64, f64) {
    let scaled = |movement: ScrollMovement, unit: f64| (movement.x() * unit, movement.y() * unit);
    match delta {
        ScrollDelta::Lines(lines) => scaled(lines, WHEEL_LINE_PIXELS),
        ScrollDelta::Pixels(pixels) => scaled(pixels, 1.0),
        _ => (0.0, 0.0),
    }
}

/// `pixels` as a length, saturating at the `Au` envelope.
fn distance(pixels: f64) -> Au {
    Au::from_px(Px::from_f64(pixels)).unwrap_or(Au::ZERO)
}

const fn pixels(count: i32) -> Au {
    Au::from_raw(count.saturating_mul(graphics::AU_PER_PX))
}

const fn vertical(y: Au) -> UiEffect {
    UiEffect::ScrollBy { x: Au::ZERO, y }
}

const fn horizontal(x: Au) -> UiEffect {
    UiEffect::ScrollBy { x, y: Au::ZERO }
}
