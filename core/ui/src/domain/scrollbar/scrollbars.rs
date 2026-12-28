//! Both bars placed in the area below the chrome: the page keeps the top left,
//! a strip takes the right edge, one the bottom, and a corner sits between.

use graphics::{Au, Point, Rect, Size};
use region::{ContentScroll, ScrollAxis};

use super::axis_bar::AxisBar;
use super::theme::ScrollbarTheme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarPart {
    BackArrow,
    ForwardArrow,
    Track,
    Handle,
}

/// A part of one of the two bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarSpot {
    pub axis: ScrollAxis,
    pub part: ScrollbarPart,
}

/// The parts drawn as under the pointer or held down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarHighlight {
    hovered: Option<BarSpot>,
    pressed: Option<BarSpot>,
}

impl BarHighlight {
    #[must_use]
    pub const fn new(hovered: Option<BarSpot>, pressed: Option<BarSpot>) -> Self {
        Self { hovered, pressed }
    }

    #[must_use]
    pub const fn hovered(self) -> Option<BarSpot> {
        self.hovered
    }

    #[must_use]
    pub const fn pressed(self) -> Option<BarSpot> {
        self.pressed
    }
}

/// The bars of one frame. Every coordinate is relative to the top left of the
/// area, which is the page's.
#[derive(Clone, Copy, Debug)]
pub struct Scrollbars {
    area: Size,
    scroll: ContentScroll,
    theme: ScrollbarTheme,
}

impl Scrollbars {
    #[must_use]
    pub const fn new(area: Size, scroll: ContentScroll, theme: ScrollbarTheme) -> Self {
        Self {
            area,
            scroll,
            theme,
        }
    }

    #[must_use]
    pub const fn theme(&self) -> &ScrollbarTheme {
        &self.theme
    }

    /// Where the strip of `axis` is, if it has one.
    #[must_use]
    pub fn strip(&self, axis: ScrollAxis) -> Option<Rect> {
        self.scroll.axis(axis)?;
        let thickness = self.theme.thickness();
        let (origin, size) = match axis {
            ScrollAxis::Vertical => (
                Point::new(self.area.width().saturating_sub(thickness), Au::ZERO),
                Size::new(thickness, self.page_height()),
            ),
            ScrollAxis::Horizontal => (
                Point::new(Au::ZERO, self.area.height().saturating_sub(thickness)),
                Size::new(self.page_width(), thickness),
            ),
        };
        size.map(|size| Rect::new(origin, size))
    }

    /// The square where the two strips would cross.
    #[must_use]
    pub fn corner(&self) -> Option<Rect> {
        let right = self.strip(ScrollAxis::Vertical)?.min_x();
        let bottom = self.strip(ScrollAxis::Horizontal)?.min_y();
        let thickness = self.theme.thickness();
        Size::new(thickness, thickness).map(|size| Rect::new(Point::new(right, bottom), size))
    }

    /// The bar of `axis` measured along it.
    #[must_use]
    pub fn bar(&self, axis: ScrollAxis) -> Option<AxisBar> {
        let strip = self.strip(axis)?.size();
        let length = match axis {
            ScrollAxis::Vertical => strip.height(),
            ScrollAxis::Horizontal => strip.width(),
        };
        let scroll = self.scroll.axis(axis)?;
        Some(AxisBar::new(length, scroll, &self.theme))
    }

    /// How far along the bar of `axis` `at` is, inside the strip or not.
    #[must_use]
    pub const fn along(&self, axis: ScrollAxis, at: Point) -> Au {
        match axis {
            ScrollAxis::Vertical => at.vertical(),
            ScrollAxis::Horizontal => at.horizontal(),
        }
    }

    /// Whether `at` is on a strip or the corner, so not on the page.
    #[must_use]
    pub fn covers(&self, at: Point) -> bool {
        self.spot_at(at).is_some() || self.corner().is_some_and(|corner| holds(corner, at))
    }

    #[must_use]
    pub fn spot_at(&self, at: Point) -> Option<BarSpot> {
        [ScrollAxis::Vertical, ScrollAxis::Horizontal]
            .into_iter()
            .filter(|&axis| self.strip(axis).is_some_and(|strip| holds(strip, at)))
            .find_map(|axis| {
                let part = self.bar(axis)?.part_at(self.along(axis, at))?;
                Some(BarSpot { axis, part })
            })
    }

    /// The width left to the page.
    const fn page_width(&self) -> Au {
        self.left_over(ScrollAxis::Vertical, self.area.width())
    }

    const fn page_height(&self) -> Au {
        self.left_over(ScrollAxis::Horizontal, self.area.height())
    }

    const fn left_over(&self, taken_by: ScrollAxis, length: Au) -> Au {
        match self.scroll.axis(taken_by) {
            Some(_) => length.saturating_sub(self.theme.thickness()),
            None => length,
        }
    }
}

fn holds(area: Rect, at: Point) -> bool {
    (area.min_x()..area.max_x()).contains(&at.horizontal())
        && (area.min_y()..area.max_y()).contains(&at.vertical())
}
