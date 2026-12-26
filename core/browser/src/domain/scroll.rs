//! Where the page is scrolled to, and the one rule that settles it against a
//! layout (#371).
//!
//! [`ScrollPosition::settled`] is pure: the painter calls it before rastering
//! and the browsing context when it adopts the layout, so the two cannot
//! disagree.

use graphics::{Au, Point, Size};
use network::Fragment;
use region::{AxisScroll, ContentScroll, ScrollAxis};

use crate::domain::scroll_bars::ScrollBars;
use crate::domain::section_targets::SectionTargets;

/// How far the viewport's top left corner is into the document. Kept in `Au`, so
/// fractional touchpad pixels add up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollOffset {
    x: Au,
    y: Au,
}

impl ScrollOffset {
    pub const TOP_LEFT: Self = Self {
        x: Au::ZERO,
        y: Au::ZERO,
    };

    #[must_use]
    pub const fn new(x: Au, y: Au) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub const fn x(self) -> Au {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> Au {
        self.y
    }

    /// The offset rounded to whole pixels, as it is drawn and hit-tested.
    #[must_use]
    pub const fn snapped(self) -> Self {
        Self::new(whole_pixels(self.x), whole_pixels(self.y))
    }
}

const fn whole_pixels(value: Au) -> Au {
    let pixel = graphics::AU_PER_PX;
    let nearest = value.raw().saturating_add(pixel / 2).div_euclid(pixel);
    Au::from_raw(nearest.saturating_mul(pixel))
}

/// What `overflow` on the viewport does to one axis (CSS Overflow L3 §3.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxisLock {
    #[default]
    Free,
    /// As [`Self::Free`], and its scrollbar shows even for a page that fits.
    Scroll,
    /// The user cannot scroll it; a section link still can.
    Hidden,
    /// Nothing scrolls it.
    Clip,
}

/// The lock of each axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollLocks {
    x: AxisLock,
    y: AxisLock,
}

impl ScrollLocks {
    #[must_use]
    pub const fn new(x: AxisLock, y: AxisLock) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub const fn axis(self, axis: ScrollAxis) -> AxisLock {
        match axis {
            ScrollAxis::Horizontal => self.x,
            ScrollAxis::Vertical => self.y,
        }
    }
}

/// What scrolling needs to know about one layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageLayout {
    page: Size,
    viewport: Size,
    locks: ScrollLocks,
    targets: SectionTargets,
    /// The scrollbars the viewport made room for.
    bars: ScrollBars,
}

impl PageLayout {
    #[must_use]
    pub const fn new(
        page: Size,
        viewport: Size,
        locks: ScrollLocks,
        targets: SectionTargets,
    ) -> Self {
        Self {
            page,
            viewport,
            locks,
            targets,
            bars: ScrollBars::NONE,
        }
    }

    /// The same layout, shown with `bars` beside its viewport.
    #[must_use]
    pub const fn with_bars(mut self, bars: ScrollBars) -> Self {
        self.bars = bars;
        self
    }

    /// What the scrollbars show of this page at `offset`.
    #[must_use]
    pub fn content_scroll(&self, offset: ScrollOffset) -> ContentScroll {
        let horizontal = AxisScroll::new(offset.x, self.viewport.width(), self.page.width());
        let vertical = AxisScroll::new(offset.y, self.viewport.height(), self.page.height());
        [
            (ScrollAxis::Horizontal, horizontal),
            (ScrollAxis::Vertical, vertical),
        ]
        .into_iter()
        .filter(|(axis, _)| self.bars.contains(*axis))
        .fold(ContentScroll::NONE, |shown, (axis, scroll)| {
            shown.with(axis, scroll)
        })
    }

    /// The size of the part of the page the viewport shows at once.
    #[must_use]
    pub const fn viewport(&self) -> Size {
        self.viewport
    }

    /// The furthest the page scrolls on each axis.
    #[must_use]
    pub const fn end(&self) -> ScrollOffset {
        ScrollOffset::new(
            overflow(self.page.width(), self.viewport.width()),
            overflow(self.page.height(), self.viewport.height()),
        )
    }
}

const fn overflow(page: Au, viewport: Au) -> Au {
    page.saturating_sub(viewport).larger(Au::ZERO)
}

/// What the offset is kept at across layouts until the user scrolls.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    Section(Fragment),
    /// Where a page returned to was left.
    Offset(ScrollOffset),
}

/// The offset of one document, and what it is being held at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScrollPosition {
    offset: ScrollOffset,
    held: Option<Held>,
}

impl ScrollPosition {
    /// The top of a new document that is to show `target`.
    #[must_use]
    pub fn at_top(target: Option<Fragment>) -> Self {
        Self {
            offset: ScrollOffset::TOP_LEFT,
            held: target.map(Held::Section),
        }
    }

    /// A page returned to: held where it was left, or at its `section` when
    /// that is not known.
    #[must_use]
    pub fn returning_to(left: Option<ScrollOffset>, section: Option<Fragment>) -> Self {
        let Some(offset) = left else {
            return Self::at_top(section);
        };
        Self {
            offset,
            held: Some(Held::Offset(offset)),
        }
    }

    /// The offset to come back to. `None` while a section waits for the first
    /// layout to say where it is.
    #[must_use]
    pub const fn kept(&self, laid_out: bool) -> Option<ScrollOffset> {
        match &self.held {
            Some(Held::Offset(offset)) => Some(*offset),
            Some(Held::Section(_)) if !laid_out => None,
            Some(Held::Section(_)) | None => Some(self.offset),
        }
    }

    #[must_use]
    pub const fn offset(&self) -> ScrollOffset {
        self.offset
    }

    /// The offset `page` is shown at: what is held if there is anything, else
    /// where the user left it, kept inside the page.
    #[must_use]
    pub fn settled(&self, page: &PageLayout) -> ScrollOffset {
        let held = match &self.held {
            Some(Held::Section(target)) => self.target_offset(target, page),
            Some(Held::Offset(offset)) => Some(*offset),
            None => None,
        };
        let wanted = held.unwrap_or(self.offset);
        let end = page.end();
        ScrollOffset::new(
            kept_inside(wanted.x, end.x, page.locks.x),
            kept_inside(wanted.y, end.y, page.locks.y),
        )
    }

    /// The target's top left. `x` moves only for a target out of sight.
    fn target_offset(&self, target: &Fragment, page: &PageLayout) -> Option<ScrollOffset> {
        let place: Point = page.targets.find(target)?;
        let left = self.offset.x;
        let shown = left..left.saturating_add(page.viewport.width());
        let x = if shown.contains(&place.horizontal()) {
            left
        } else {
            place.horizontal()
        };
        Some(ScrollOffset::new(x, place.vertical()))
    }

    /// Goes back to `offset`, letting go of anything held.
    pub fn restore(&mut self, offset: ScrollOffset) {
        self.offset = offset;
        self.held = None;
    }

    /// Takes the offset `page` is shown at.
    pub fn settle(&mut self, page: &PageLayout) {
        self.offset = self.settled(page);
    }

    /// Goes to `target` and holds it until the user scrolls.
    pub fn jump(&mut self, target: Fragment) {
        self.held = Some(Held::Section(target));
    }

    /// The user moved by a distance: what was held is let go.
    pub fn move_by(&mut self, x: Au, y: Au, page: &PageLayout) {
        let end = page.end();
        let moved = ScrollOffset::new(
            self.offset.x.saturating_add(x),
            self.offset.y.saturating_add(y),
        );
        self.move_to(moved, end, page);
    }

    /// The user put one axis at `offset`, as a scrollbar does.
    pub fn move_along(&mut self, axis: ScrollAxis, offset: Au, page: &PageLayout) {
        let wanted = match axis {
            ScrollAxis::Horizontal => ScrollOffset::new(offset, self.offset.y),
            ScrollAxis::Vertical => ScrollOffset::new(self.offset.x, offset),
        };
        self.move_to(wanted, page.end(), page);
    }

    /// The user went to the top; `x` stays.
    pub fn move_to_top(&mut self, page: &PageLayout) {
        self.move_to(ScrollOffset::new(self.offset.x, Au::ZERO), page.end(), page);
    }

    /// The user went to the bottom; `x` stays.
    pub fn move_to_bottom(&mut self, page: &PageLayout) {
        let end = page.end();
        self.move_to(ScrollOffset::new(self.offset.x, end.y), end, page);
    }

    fn move_to(&mut self, wanted: ScrollOffset, end: ScrollOffset, page: &PageLayout) {
        self.held = None;
        self.offset = ScrollOffset::new(
            user_axis(self.offset.x, wanted.x, end.x, page.locks.x),
            user_axis(self.offset.y, wanted.y, end.y, page.locks.y),
        );
    }
}

/// Where a locked or free axis may rest.
const fn kept_inside(wanted: Au, end: Au, lock: AxisLock) -> Au {
    match lock {
        AxisLock::Clip => Au::ZERO,
        AxisLock::Free | AxisLock::Scroll | AxisLock::Hidden => {
            wanted.larger(Au::ZERO).smaller(end)
        }
    }
}

/// Where the user's scroll leaves an axis at `current`.
const fn user_axis(current: Au, wanted: Au, end: Au, lock: AxisLock) -> Au {
    match lock {
        AxisLock::Free | AxisLock::Scroll => kept_inside(wanted, end, lock),
        AxisLock::Hidden | AxisLock::Clip => current,
    }
}
