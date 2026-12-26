//! Which scrollbars a layout asks for (#468).

use graphics::Size;
use region::ScrollAxis;

use crate::domain::scroll::{AxisLock, ScrollLocks};

/// A set of the two scrollbars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollBars {
    horizontal: bool,
    vertical: bool,
}

impl ScrollBars {
    pub const NONE: Self = Self {
        horizontal: false,
        vertical: false,
    };

    /// The set with the bar of `axis` in it.
    #[must_use]
    pub const fn with(mut self, axis: ScrollAxis) -> Self {
        match axis {
            ScrollAxis::Horizontal => self.horizontal = true,
            ScrollAxis::Vertical => self.vertical = true,
        }
        self
    }

    #[must_use]
    pub const fn contains(self, axis: ScrollAxis) -> bool {
        match axis {
            ScrollAxis::Horizontal => self.horizontal,
            ScrollAxis::Vertical => self.vertical,
        }
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            horizontal: self.horizontal || other.horizontal,
            vertical: self.vertical || other.vertical,
        }
    }

    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self {
            horizontal: self.horizontal && other.horizontal,
            vertical: self.vertical && other.vertical,
        }
    }

    /// The bars a `page` shown in a `viewport` calls for: one the lock always
    /// shows, or one a free axis overflows. A `hidden` or `clip` axis has none.
    #[must_use]
    pub fn needed(page: Size, viewport: Size, locks: ScrollLocks) -> Self {
        let lengths = [
            (ScrollAxis::Horizontal, page.width() > viewport.width()),
            (ScrollAxis::Vertical, page.height() > viewport.height()),
        ];
        lengths
            .into_iter()
            .filter(|&(axis, overflows)| match locks.axis(axis) {
                AxisLock::Scroll => true,
                AxisLock::Free => overflows,
                AxisLock::Hidden | AxisLock::Clip => false,
            })
            .fold(Self::NONE, |bars, (axis, _)| bars.with(axis))
    }
}

#[cfg(test)]
mod tests {
    use graphics::{Au, Point, Size};
    use region::ScrollAxis::{Horizontal, Vertical};

    use super::ScrollBars;
    use crate::domain::scroll::{AxisLock, PageLayout, ScrollLocks, ScrollPosition};
    use crate::domain::section_targets::SectionTargets;

    fn au(pixels: i32) -> Au {
        Au::from_whole_px(pixels).expect("fits")
    }

    fn size(width: i32, height: i32) -> Size {
        Size::new(au(width), au(height)).expect("non-negative")
    }

    fn needed(page: Size, x: AxisLock, y: AxisLock) -> ScrollBars {
        ScrollBars::needed(page, size(100, 100), ScrollLocks::new(x, y))
    }

    #[test]
    fn a_free_axis_has_a_bar_only_when_the_page_overflows_it() {
        let bars = needed(size(100, 101), AxisLock::Free, AxisLock::Free);

        assert_eq!(bars, ScrollBars::NONE.with(Vertical));
    }

    #[test]
    fn scroll_always_shows_and_hidden_and_clip_never_do() {
        let fits = needed(size(50, 50), AxisLock::Scroll, AxisLock::Free);
        let locked = needed(size(500, 500), AxisLock::Hidden, AxisLock::Clip);

        assert_eq!(fits, ScrollBars::NONE.with(Horizontal));
        assert_eq!(locked, ScrollBars::NONE);
    }

    #[test]
    fn the_bars_report_the_offset_of_the_axes_that_have_one() {
        let locks = ScrollLocks::default();
        let page = PageLayout::new(
            size(100, 300),
            size(100, 100),
            locks,
            SectionTargets::default(),
        )
        .with_bars(ScrollBars::NONE.with(Vertical));
        let mut position = ScrollPosition::default();

        position.move_along(Vertical, au(500), &page);
        let shown = page.content_scroll(position.offset());

        let vertical = shown.axis(Vertical).expect("has a bar");
        assert_eq!((vertical.offset(), vertical.end()), (au(200), au(200)));
        assert_eq!(shown.axis(Horizontal), None);
        assert_eq!(position.offset().x(), Point::ORIGIN.horizontal());
    }
}
