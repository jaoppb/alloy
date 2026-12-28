//! What the primary button does over the address bar: clicks that place the
//! caret or select, and drags that extend a selection.

use core::cmp::Ordering;
use core::time::Duration;

use window::PhysicalPosition;

use crate::application::omnibox::BarView;
use crate::domain::omnibox::{Motion, OmniboxState};

/// How soon and how close a press must follow to count as one more click.
const MULTI_CLICK_TIME: Duration = Duration::from_millis(400);
const MULTI_CLICK_PIXELS: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clicks {
    Single,
    Double,
    Triple,
}

/// The press before, for counting.
#[derive(Clone, Copy, Debug)]
struct LastPress {
    at: Duration,
    position: PhysicalPosition,
    clicks: Clicks,
}

impl LastPress {
    fn followed_by(self, at: Duration, position: PhysicalPosition) -> Clicks {
        let soon = at.saturating_sub(self.at) <= MULTI_CLICK_TIME;
        let close = (position.x() - self.position.x()).abs() <= MULTI_CLICK_PIXELS
            && (position.y() - self.position.y()).abs() <= MULTI_CLICK_PIXELS;
        match self.clicks {
            _ if !(soon && close) => Clicks::Single,
            Clicks::Single => Clicks::Double,
            Clicks::Double => Clicks::Triple,
            Clicks::Triple => Clicks::Single,
        }
    }
}

/// What the button held down is selecting.
#[derive(Clone, Copy, Debug, Default)]
enum Drag {
    #[default]
    Nothing,
    /// A press on a bar without focus: releasing it selects everything, moving
    /// selects from `anchor`.
    Focusing { anchor: usize, from: f64 },
    /// From `anchor` to the pointer.
    Characters { anchor: usize },
    /// Whole words, always including the one first pressed.
    Words { start: usize, end: usize },
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BarPointer {
    last: Option<LastPress>,
    drag: Drag,
    /// The bar's revision after the pointer last set it: any other means that
    /// something else touched the bar since, which ends the drag.
    seen: u64,
}

impl BarPointer {
    /// A press at `offset`; `extend` is Shift.
    pub(super) fn press(
        &mut self,
        state: &mut OmniboxState,
        offset: usize,
        position: PhysicalPosition,
        at: Duration,
        extend: bool,
    ) {
        let clicks = self.count(state.is_focused(), position, at);
        self.drag = match clicks {
            _ if !state.is_focused() => Self::focus(state, offset, position),
            Clicks::Single => Self::place(state, offset, extend),
            Clicks::Double => Self::word(state, offset),
            Clicks::Triple => {
                state.select_all_by_user();
                Drag::Nothing
            }
        };
        self.seen = state.revision();
    }

    /// Drops the drag if a key, a clipboard answer or a page load touched the
    /// bar since the pointer did.
    const fn end_if_touched(&mut self, state: &OmniboxState) {
        if state.revision() != self.seen {
            self.drag = Drag::Nothing;
        }
    }

    /// Another button, another target: the next press starts counting again.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    fn count(&mut self, focused: bool, position: PhysicalPosition, at: Duration) -> Clicks {
        let last = self.last.filter(|_| focused);
        let clicks = last.map_or(Clicks::Single, |last| last.followed_by(at, position));
        self.last = Some(LastPress {
            at,
            position,
            clicks,
        });
        clicks
    }

    fn focus(state: &mut OmniboxState, offset: usize, position: PhysicalPosition) -> Drag {
        state.focus();
        state.place_caret(offset);
        Drag::Focusing {
            anchor: offset,
            from: position.x(),
        }
    }

    fn place(state: &mut OmniboxState, offset: usize, extend: bool) -> Drag {
        if !extend {
            state.place_caret(offset);
            return Drag::Characters { anchor: offset };
        }
        state.extend_to(offset);
        let anchor = state.selection().map_or(offset, |range| {
            if range.start == offset {
                range.end
            } else {
                range.start
            }
        });
        Drag::Characters { anchor }
    }

    fn word(state: &mut OmniboxState, offset: usize) -> Drag {
        let word = state.word_at(offset);
        state.select(word.start, word.end);
        Drag::Words {
            start: word.start,
            end: word.end,
        }
    }

    /// The pointer moved to `x`, over `offset`.
    pub(super) fn drag(&mut self, state: &mut OmniboxState, offset: usize, x: f64) {
        self.end_if_touched(state);
        self.follow(state, offset, x);
        self.seen = state.revision();
    }

    fn follow(&mut self, state: &mut OmniboxState, offset: usize, x: f64) {
        match self.drag {
            Drag::Nothing => {}
            Drag::Focusing { anchor, from } => {
                if (x - from).abs() > MULTI_CLICK_PIXELS {
                    self.drag = Drag::Characters { anchor };
                    state.select(anchor, offset);
                }
            }
            Drag::Characters { anchor } => state.select(anchor, offset),
            Drag::Words { start, end } => {
                let word = state.word_at(offset);
                if word.start < start {
                    state.select(end, word.start);
                    return;
                }
                state.select(start, word.end.max(end));
            }
        }
    }

    /// The button is still down with the pointer at `x`: past an edge of the
    /// text the selection keeps growing, one step at least, which scrolls it.
    pub(super) fn hold(&mut self, state: &mut OmniboxState, view: &BarView, x_raw: f64, x: f64) {
        let caret = state.cursor_position().byte_offset();
        let under = view.offset_at(x_raw);
        let offset = match view.side_of(x_raw) {
            Ordering::Equal => return,
            Ordering::Less => under.min(Motion::Left.destination(&state.text(), caret)),
            Ordering::Greater => under.max(Motion::Right.destination(&state.text(), caret)),
        };
        self.drag(state, offset, x);
    }

    /// The press is over, released or lost.
    pub(super) fn end(&mut self, state: &mut OmniboxState) {
        self.end_if_touched(state);
        if matches!(self.drag, Drag::Focusing { .. }) {
            state.select_all();
        }
        self.drag = Drag::Nothing;
    }
}
