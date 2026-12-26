//! A primary-button press on a scrollbar, from the press to the release. The
//! events are [`crate::PointerCapture`]'s; this says what they mean for a bar.

use graphics::{Au, Point};

use super::action::{ARROW_STEP, BarAction};
use super::scrollbars::{BarSpot, ScrollbarPart, Scrollbars};

/// The hold ticks before a held arrow repeats: 300 ms at 50 ms each.
const REPEAT_AFTER_TICKS: u32 = 6;

/// What is held, and where on the handle the pointer took hold.
#[derive(Clone, Copy, Debug)]
pub struct ScrollbarPress {
    spot: BarSpot,
    grab: Au,
    /// Where along the bar the pointer was last, so that only movement along
    /// it scrolls.
    along: Au,
    ticks: u32,
}

impl ScrollbarPress {
    /// The press at `at`, and what it does at once: an arrow steps, the empty
    /// track puts the handle's middle there and holds it from then on.
    #[must_use]
    pub fn begin(bars: &Scrollbars, at: Point) -> Option<(Self, Option<BarAction>)> {
        let spot = bars.spot_at(at)?;
        let bar = bars.bar(spot.axis)?;
        let along = bars.along(spot.axis, at);
        let handle = bar.handle();
        let mut press = Self {
            spot,
            grab: Au::ZERO,
            along,
            ticks: 0,
        };
        let action = match spot.part {
            ScrollbarPart::BackArrow | ScrollbarPart::ForwardArrow => press.step(),
            ScrollbarPart::Handle => {
                press.grab = handle.map_or(Au::ZERO, |handle| along.saturating_sub(handle.start()));
                None
            }
            ScrollbarPart::Track => handle.and_then(|handle| {
                press.spot.part = ScrollbarPart::Handle;
                press.grab = Au::from_raw(handle.length().raw() / 2);
                press.follow(bars, along)
            }),
        };
        Some((press, action))
    }

    /// What is held down, to draw it so.
    #[must_use]
    pub const fn spot(&self) -> BarSpot {
        self.spot
    }

    /// The pointer moved, however far from the strip: a held handle follows.
    #[must_use]
    pub fn dragged(&mut self, bars: &Scrollbars, at: Point) -> Option<BarAction> {
        let along = bars.along(self.spot.axis, at);
        if self.spot.part != ScrollbarPart::Handle || along == self.along {
            return None;
        }
        self.along = along;
        self.follow(bars, along)
    }

    /// A hold tick: a held arrow repeats, after a delay and only while the
    /// pointer is still on it.
    #[must_use]
    pub fn ticked(&mut self, bars: &Scrollbars, at: Point) -> Option<BarAction> {
        self.ticks = self.ticks.saturating_add(1);
        if self.ticks < REPEAT_AFTER_TICKS || bars.spot_at(at) != Some(self.spot) {
            return None;
        }
        self.step()
    }

    const fn step(&self) -> Option<BarAction> {
        let distance = match self.spot.part {
            ScrollbarPart::BackArrow => Au::ZERO.saturating_sub(ARROW_STEP),
            ScrollbarPart::ForwardArrow => ARROW_STEP,
            ScrollbarPart::Track | ScrollbarPart::Handle => return None,
        };
        Some(BarAction::ScrollBy {
            axis: self.spot.axis,
            distance,
        })
    }

    /// The handle may have shrunk under the grab: a grab past its end takes
    /// hold of the end.
    fn follow(&self, bars: &Scrollbars, along: Au) -> Option<BarAction> {
        let axis = self.spot.axis;
        let bar = bars.bar(axis)?;
        let start = along.saturating_sub(self.grab.smaller(bar.handle()?.length()));
        let offset = bar.offset_for(start)?;
        Some(BarAction::ScrollTo { axis, offset })
    }
}
