//! What the compositor is asked to draw: borrowed views of the session's
//! state, built fresh for each render so the compositor keeps none of it.

use std::sync::Arc;

use browser::{Document, ScrollPosition};
use graphics::SurfaceSize as LayerSize;
use ui::{
    BarHighlight, ButtonHighlight, NavigationFacts, OmniboxState, OmniboxTheme, ScrollbarTheme,
};
use window::SurfaceSize;

/// The chrome strip: the omnibox's state, the navigation buttons', the theme it is painted with, and the size of
/// the layer it is rastered into.
pub struct ChromeScene<'a> {
    omnibox: &'a OmniboxState,
    theme: &'a OmniboxTheme,
    size: LayerSize,
    navigation: NavigationFacts,
    highlight: ButtonHighlight,
}

impl<'a> ChromeScene<'a> {
    #[must_use]
    pub fn new(omnibox: &'a OmniboxState, theme: &'a OmniboxTheme, size: LayerSize) -> Self {
        Self {
            omnibox,
            theme,
            size,
            navigation: NavigationFacts::default(),
            highlight: ButtonHighlight::default(),
        }
    }

    /// Says what the navigation buttons offer and which the pointer is on;
    /// without this they are all disabled.
    #[must_use]
    pub const fn with_navigation(
        mut self,
        navigation: NavigationFacts,
        highlight: ButtonHighlight,
    ) -> Self {
        self.navigation = navigation;
        self.highlight = highlight;
        self
    }

    pub(super) const fn navigation(&self) -> NavigationFacts {
        self.navigation
    }

    pub(super) const fn highlight(&self) -> ButtonHighlight {
        self.highlight
    }

    pub(super) const fn omnibox(&self) -> &OmniboxState {
        self.omnibox
    }

    pub(super) const fn theme(&self) -> &OmniboxTheme {
        self.theme
    }

    pub(super) const fn size(&self) -> LayerSize {
        self.size
    }
}

/// The page: the document to lay out, if one is loaded, and the size the
/// viewport leaves for it — `None` when it leaves no rows (#118).
pub struct ContentScene<'a> {
    document: Option<&'a Document>,
    size: Option<LayerSize>,
    scroll: &'a ScrollPosition,
    bars: Option<BarStyle>,
}

/// How the scrollbars are drawn this frame.
#[derive(Clone, Copy)]
pub(super) struct BarStyle {
    pub(super) theme: ScrollbarTheme,
    pub(super) highlight: BarHighlight,
}

impl<'a> ContentScene<'a> {
    #[must_use]
    pub const fn new(
        document: Option<&'a Document>,
        size: Option<LayerSize>,
        scroll: &'a ScrollPosition,
    ) -> Self {
        Self {
            document,
            size,
            scroll,
            bars: None,
        }
    }

    /// Gives a page that needs them scrollbars, each in a strip beside it
    /// (#468). Without this the page has the whole size and no bar.
    #[must_use]
    pub const fn with_scrollbars(mut self, theme: ScrollbarTheme, highlight: BarHighlight) -> Self {
        self.bars = Some(BarStyle { theme, highlight });
        self
    }

    pub(super) const fn bars(&self) -> Option<BarStyle> {
        self.bars
    }

    pub(super) const fn scroll(&self) -> &'a ScrollPosition {
        self.scroll
    }

    pub(super) const fn document(&self) -> Option<&'a Document> {
        self.document
    }

    pub(super) const fn size(&self) -> Option<LayerSize> {
        self.size
    }
}

/// Both layers' inputs, the fonts they share, and the viewport they stack to.
pub struct Scene<'a, F> {
    chrome: ChromeScene<'a>,
    content: ContentScene<'a>,
    fonts: &'a Arc<F>,
    viewport: SurfaceSize,
}

impl<'a, F> Scene<'a, F> {
    #[must_use]
    pub const fn new(
        chrome: ChromeScene<'a>,
        content: ContentScene<'a>,
        fonts: &'a Arc<F>,
        viewport: SurfaceSize,
    ) -> Self {
        Self {
            chrome,
            content,
            fonts,
            viewport,
        }
    }

    pub(super) const fn chrome(&self) -> &ChromeScene<'a> {
        &self.chrome
    }

    pub(super) const fn content(&self) -> &ContentScene<'a> {
        &self.content
    }

    pub(super) const fn fonts(&self) -> &'a Arc<F> {
        self.fonts
    }

    pub(super) const fn viewport(&self) -> SurfaceSize {
        self.viewport
    }
}
