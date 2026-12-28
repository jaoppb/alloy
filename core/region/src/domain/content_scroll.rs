//! What `core/ui` is told of how the page is scrolled, to draw and hit-test its
//! scrollbars (#468).

use graphics::Au;

/// A direction the page scrolls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollAxis {
    Horizontal,
    Vertical,
}

/// One axis of a scrolled page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AxisScroll {
    offset: Au,
    visible: Au,
    page: Au,
}

impl AxisScroll {
    /// A page `page` long of which `visible` shows at once, from `offset` on.
    #[must_use]
    pub const fn new(offset: Au, visible: Au, page: Au) -> Self {
        Self {
            offset,
            visible,
            page,
        }
    }

    #[must_use]
    pub const fn offset(self) -> Au {
        self.offset
    }

    #[must_use]
    pub const fn visible(self) -> Au {
        self.visible
    }

    #[must_use]
    pub const fn page(self) -> Au {
        self.page
    }

    /// The furthest the axis scrolls; zero for a page that fits.
    #[must_use]
    pub const fn end(self) -> Au {
        self.page.saturating_sub(self.visible).larger(Au::ZERO)
    }
}

/// The axes that have a scrollbar, and where each stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentScroll {
    horizontal: Option<AxisScroll>,
    vertical: Option<AxisScroll>,
}

impl ContentScroll {
    /// No scrollbar at all.
    pub const NONE: Self = Self {
        horizontal: None,
        vertical: None,
    };

    /// The same, with a scrollbar on `axis` too.
    #[must_use]
    pub const fn with(mut self, axis: ScrollAxis, scroll: AxisScroll) -> Self {
        match axis {
            ScrollAxis::Horizontal => self.horizontal = Some(scroll),
            ScrollAxis::Vertical => self.vertical = Some(scroll),
        }
        self
    }

    /// The scrollbar of `axis`, if it has one.
    #[must_use]
    pub const fn axis(self, axis: ScrollAxis) -> Option<AxisScroll> {
        match axis {
            ScrollAxis::Horizontal => self.horizontal,
            ScrollAxis::Vertical => self.vertical,
        }
    }
}
