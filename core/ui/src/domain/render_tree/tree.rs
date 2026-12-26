//! The browser UI render tree.
//!
//! Models the hierarchical layout of browser user interface elements
//! (chrome top-bar, omnibox input area, and web content viewport with links)
//! within the window surface. Provides unified hit-testing without ad-hoc
//! coordinate offsets or brittle coordinate checks.

use graphics::{Au, Point, Px, Rect, Size};
use region::{ContentRegion, ContentScroll};
use window::{PhysicalPosition, SurfaceSize};

use super::builder::{build_chrome_node, build_content_node};
use super::hit_geometry::snapped_raw_au;
use super::hit_target::UiHitTarget;
use super::node::UiNode;
use super::node_children::UiNodeChildren;
use super::node_kind::UiNodeKind;
use crate::domain::error::UiError;
use crate::domain::scrollbar::{ScrollbarTheme, Scrollbars};
use crate::domain::theme::{ChromeHeight, OmniboxTheme};

/// `pixels` rounded to a whole one; `None` when it is not finite.
fn whole_pixel(pixels: f64) -> Option<Au> {
    pixels
        .is_finite()
        .then(|| Au::from_px(Px::from_f64(pixels.round())))
        .flatten()
}

/// The browser UI render tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiRenderTree {
    viewport: SurfaceSize,
    chrome_height: ChromeHeight,
    root: UiNode,
    /// How far the page on screen is scrolled.
    scroll: Point,
    /// The scrollbars on screen.
    bars: (ContentScroll, ScrollbarTheme),
}

impl UiRenderTree {
    /// Builds a new UI render tree for the specified window viewport and
    /// content link regions, with the chrome laid out by the same `theme`
    /// the omnibox painter draws it with.
    ///
    /// # Errors
    ///
    /// Returns [`UiError::InvalidDimensions`] if the viewport height is less than
    /// or equal to the chrome height, or if dimensions cannot be converted to app units.
    pub fn build(
        viewport: SurfaceSize,
        theme: &OmniboxTheme,
        regions: impl IntoIterator<Item = ContentRegion>,
    ) -> Result<Self, UiError> {
        let chrome_height = theme.chrome_height();
        let width_in_app_units =
            Au::from_surface_length(viewport.width()).ok_or(UiError::InvalidDimensions)?;
        let height_in_app_units =
            Au::from_surface_length(viewport.height()).ok_or(UiError::InvalidDimensions)?;
        let chrome_height_au = chrome_height.to_au();

        if height_in_app_units <= chrome_height_au {
            return Err(UiError::InvalidDimensions);
        }

        let content_height_au = Au::from_raw(
            height_in_app_units
                .raw()
                .saturating_sub(chrome_height_au.raw()),
        );
        let window_size =
            Size::new(width_in_app_units, height_in_app_units).ok_or(UiError::InvalidDimensions)?;
        let window_bounds = Rect::new(Point::new(Au::ZERO, Au::ZERO), window_size);

        let chrome_node = build_chrome_node(width_in_app_units, theme)?;
        let content_node = build_content_node(
            width_in_app_units,
            chrome_height_au,
            content_height_au,
            regions,
        )?;

        let mut children = UiNodeChildren::new();
        children.push(chrome_node);
        children.push(content_node);
        let window_node = UiNode::with_children(UiNodeKind::Window, window_bounds, children);

        Ok(Self {
            viewport,
            chrome_height,
            root: window_node,
            scroll: Point::ORIGIN,
            bars: (ContentScroll::NONE, ScrollbarTheme::DEFAULT),
        })
    }

    #[must_use]
    pub const fn viewport(&self) -> SurfaceSize {
        self.viewport
    }

    #[must_use]
    pub const fn chrome_height(&self) -> ChromeHeight {
        self.chrome_height
    }

    #[must_use]
    pub const fn root(&self) -> &UiNode {
        &self.root
    }

    /// A safe fallback UI tree when viewport dimensions cannot be converted.
    #[must_use]
    pub fn fallback(viewport: SurfaceSize, theme: &OmniboxTheme) -> Self {
        Self {
            viewport,
            chrome_height: theme.chrome_height(),
            root: UiNode::new(UiNodeKind::Window, Rect::default()),
            scroll: Point::ORIGIN,
            bars: (ContentScroll::NONE, ScrollbarTheme::DEFAULT),
        }
    }

    /// Says which scrollbars the frame on screen has beside its page.
    pub const fn set_scrollbars(&mut self, scroll: ContentScroll, theme: ScrollbarTheme) {
        self.bars = (scroll, theme);
    }

    /// What [`Self::set_scrollbars`] was last told.
    #[must_use]
    pub const fn content_scroll(&self) -> ContentScroll {
        self.bars.0
    }

    /// The scrollbars on screen, placed in the area below the chrome.
    #[must_use]
    pub fn scrollbars(&self) -> Option<Scrollbars> {
        let (scroll, theme) = self.bars;
        if scroll == ContentScroll::NONE {
            return None;
        }
        let rows = self.content_size().ok().flatten()?;
        let width = Au::from_surface_length(rows.width())?;
        let height = Au::from_surface_length(rows.height())?;
        Some(Scrollbars::new(Size::new(width, height)?, scroll, theme))
    }

    /// `position` relative to the top left of the area below the chrome,
    /// which may be outside it.
    #[must_use]
    pub fn content_point(&self, position: PhysicalPosition) -> Option<Point> {
        let x = whole_pixel(position.x())?;
        let y = whole_pixel(position.y())?;
        let top = self.chrome_height.to_au();
        Some(Point::new(x, y.saturating_sub(top)))
    }

    /// Says how far the page on screen is scrolled. The content's link regions
    /// are in document coordinates, so this is applied once, at the content
    /// node.
    pub const fn set_scroll(&mut self, scroll: Point) {
        self.scroll = scroll;
    }

    /// How far the page on screen is scrolled.
    #[must_use]
    pub const fn scroll(&self) -> Point {
        self.scroll
    }

    /// Hit-tests a pointer position in window physical coordinates against the UI tree.
    #[must_use]
    pub fn hit_test(&self, position: PhysicalPosition) -> Option<UiHitTarget> {
        if self.is_on_a_scrollbar(position) {
            return Some(UiHitTarget::Scrollbar);
        }
        let x = snapped_raw_au(position.x())?;
        let y = snapped_raw_au(position.y())?;
        self.root.hit_test(x, y, self.scroll)
    }

    /// The strips lie over the content node, so they are asked first.
    fn is_on_a_scrollbar(&self, position: PhysicalPosition) -> bool {
        let bars = self.scrollbars();
        let at = self.content_point(position);
        bars.zip(at).is_some_and(|(bars, at)| bars.covers(at))
    }
}
