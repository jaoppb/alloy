//! One scrollbar measured along its own axis: an arrow button at each end, the
//! track between them and the handle on it.

use graphics::Au;
use region::AxisScroll;

use super::scrollbars::ScrollbarPart;
use super::theme::ScrollbarTheme;

/// A stretch of a bar, from its beginning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    start: Au,
    length: Au,
}

impl Span {
    #[must_use]
    pub const fn start(self) -> Au {
        self.start
    }

    #[must_use]
    pub const fn length(self) -> Au {
        self.length
    }

    #[must_use]
    pub const fn end(self) -> Au {
        self.start.saturating_add(self.length)
    }

    fn contains(self, along: Au) -> bool {
        (self.start..self.end()).contains(&along)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AxisBar {
    length: Au,
    arrow: Au,
    minimum_handle: Au,
    scroll: AxisScroll,
}

impl AxisBar {
    /// A bar `length` long showing `scroll`.
    #[must_use]
    pub const fn new(length: Au, scroll: AxisScroll, theme: &ScrollbarTheme) -> Self {
        let half = Au::from_raw(length.raw() / 2);
        Self {
            length,
            arrow: theme.thickness().smaller(half),
            minimum_handle: theme.minimum_handle(),
            scroll,
        }
    }

    #[must_use]
    pub const fn back_arrow(&self) -> Span {
        Span {
            start: Au::ZERO,
            length: self.arrow,
        }
    }

    #[must_use]
    pub const fn forward_arrow(&self) -> Span {
        Span {
            start: self.length.saturating_sub(self.arrow),
            length: self.arrow,
        }
    }

    const fn track(&self) -> Span {
        let buttons = self.arrow.saturating_add(self.arrow);
        Span {
            start: self.arrow,
            length: self.length.saturating_sub(buttons).larger(Au::ZERO),
        }
    }

    /// Whether there is anywhere to scroll to.
    #[must_use]
    pub const fn scrolls(&self) -> bool {
        !self.scroll.end().is_zero()
    }

    /// The handle: as long as the visible part of the page is of the whole, and
    /// as far along the track as the offset is of its end. `None` when the page
    /// fits or the track cannot hold one.
    #[must_use]
    pub fn handle(&self) -> Option<Span> {
        let track = self.track();
        if !self.scrolls() || track.length < self.minimum_handle {
            return None;
        }
        let share = scaled(track.length, self.scroll.visible(), self.scroll.page());
        let length = share.larger(self.minimum_handle).smaller(track.length);
        let travel = track.length.saturating_sub(length);
        let gone = scaled(travel, self.scroll.offset(), self.scroll.end());
        Some(Span {
            start: track.start.saturating_add(gone.smaller(travel)),
            length,
        })
    }

    /// The offset that puts the handle's beginning at `start`.
    #[must_use]
    pub fn offset_for(&self, start: Au) -> Option<Au> {
        let track = self.track();
        let travel = track.length.saturating_sub(self.handle()?.length);
        let gone = start
            .saturating_sub(track.start)
            .larger(Au::ZERO)
            .smaller(travel);
        Some(scaled(self.scroll.end(), gone, travel))
    }

    #[must_use]
    pub fn part_at(&self, along: Au) -> Option<ScrollbarPart> {
        let whole = Span {
            start: Au::ZERO,
            length: self.length,
        };
        if !whole.contains(along) {
            return None;
        }
        let parts = [
            (Some(self.back_arrow()), ScrollbarPart::BackArrow),
            (Some(self.forward_arrow()), ScrollbarPart::ForwardArrow),
            (self.handle(), ScrollbarPart::Handle),
        ];
        let found = parts
            .into_iter()
            .find(|(span, _)| span.is_some_and(|span| span.contains(along)));
        Some(found.map_or(ScrollbarPart::Track, |(_, part)| part))
    }
}

/// `length * part / whole`, or zero for an empty `whole`.
fn scaled(length: Au, part: Au, whole: Au) -> Au {
    let product = i64::from(length.raw()).saturating_mul(i64::from(part.raw()));
    let share = product.checked_div(i64::from(whole.raw())).unwrap_or(0);
    Au::from_raw(i32::try_from(share).unwrap_or(i32::MAX))
}
