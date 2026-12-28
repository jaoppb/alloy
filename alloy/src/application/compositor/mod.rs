//! The layered compositor (`ADR-0019` addendum, #108): the chrome and the
//! content are rasterized into separate cached layers, so a change to one
//! never re-rasters the other.
//!
//! The compositor owns the raster backends and reaches them only through the
//! [`RenderBackend`] port; the composition root decides which backend that is.
//! It is handed a [`Scene`] and the accumulated [`PendingDamage`], decides
//! which layers to re-raster, and tells the caller what it laid out and
//! whether a frame went out. It knows nothing of sessions or navigation.

mod bars;
mod damage;
mod frame;
mod pixel;
mod present_failures;
mod scene;
mod shift;

use std::sync::Arc;

use browser::{ImageStore, LayoutReport, ScrollOffset, error_page};
use css::{StyleSheetSet, SystemFonts};
use graphics::{Au, DisplayListBuilder, FontProvider, RenderBackend, SurfaceSize as LayerSize};
use region::ContentScroll;
use tracing::trace_span;
use ui::{OmniboxPainter, paint_navigation};
use window::Presenter;

pub use self::damage::{Damage, PendingDamage};
use self::frame::{Area, ComposedFrame, Layer, Strips};
use self::present_failures::PresentFailures;
pub use self::present_failures::Retry;
pub use self::scene::{ChromeScene, ContentScene, Scene};
use self::shift::RetainedPage;
use crate::application::bar_passes::Gutter;
use crate::application::phase::PHASE;
use crate::application::pipeline::{
    Styling, draw_page, raster_frame, render_dom_with_links, surface_length_to_au,
};
use crate::error::AlloyError;

/// What one layer holds.
enum LayerSlot {
    /// Never rastered: nothing can be composed yet.
    Pending,
    /// The viewport leaves no rows for this layer (#118); valid, and shown as
    /// nothing.
    Empty,
    Raster(Layer),
}

impl LayerSlot {
    const fn is_pending(&self) -> bool {
        matches!(self, Self::Pending)
    }

    const fn layer(&self) -> Option<&Layer> {
        match self {
            Self::Raster(layer) => Some(layer),
            Self::Pending | Self::Empty => None,
        }
    }

    /// The last rastered layer cut or padded to `size`, or a blank one when
    /// there is none: what a layer shows when its raster fails.
    fn kept_or_blank(&self, size: LayerSize) -> Self {
        Self::Raster(
            self.layer()
                .map_or_else(|| Layer::blank(size), |layer| layer.fitted(size)),
        )
    }
}

/// Whether a render put a frame on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    Shown,
    /// A layer has never been rastered, so there is nothing to compose.
    NotYet,
    /// The presenter refused the composed frame, which is kept for a retry.
    Failed(Retry),
    /// No damage was taken, so nothing was composed or presented. Keeps an
    /// idle session idle: the caller must not re-arm a redraw for this.
    Unchanged,
}

impl Presented {
    #[must_use]
    pub const fn is_shown(self) -> bool {
        matches!(self, Self::Shown)
    }

    /// Whether the caller should ask the window for a redraw to retry.
    #[must_use]
    pub const fn wants_retry(self) -> bool {
        matches!(self, Self::Failed(Retry::Redraw))
    }
}

/// What a render did to the content layer.
pub enum Layout {
    /// The content layer was not touched: no content damage, or no document
    /// to lay out (that damage is dropped).
    Untouched,
    /// The viewport leaves no rows below the chrome.
    NoRows,
    /// The page could not be rastered; the layer shows the error card, or
    /// nothing, and has no links.
    Failed,
    /// The document was laid out.
    Done(LayoutReport),
}

/// The outcome of [`Compositor::render`].
pub struct Rendered {
    presented: Presented,
    layout: Layout,
    unscrolled: Option<ScrollOffset>,
}

impl Rendered {
    /// The offset still on screen, when a scroll could not be drawn and the
    /// document's offset has to go back to it.
    #[must_use]
    pub const fn unscrolled(&self) -> Option<ScrollOffset> {
        self.unscrolled
    }

    #[must_use]
    pub const fn presented(&self) -> Presented {
        self.presented
    }

    /// Hands over what happened to the content layer. The frame that shows it
    /// may not be out yet ([`Self::presented`]).
    #[must_use]
    pub fn into_layout(self) -> Layout {
        self.layout
    }
}

/// Two cached layers and the last frame composed from them.
pub struct Compositor<B> {
    chrome_backend: B,
    content_backend: B,
    chrome: LayerSlot,
    /// The last chrome raster failed, so the next damage draws it again.
    chrome_stale: bool,
    content: LayerSlot,
    /// What `content` was drawn from; `None` for an error card or no page.
    retained: Option<RetainedPage>,
    frame: Option<ComposedFrame>,
    present_failures: PresentFailures,
    /// The host's fonts for pages that name one; `None` keeps the default.
    system_fonts: Option<Arc<dyn SystemFonts>>,
}

impl<B: RenderBackend> Compositor<B> {
    /// A compositor rasterizing the chrome with `chrome_backend` and the page
    /// with `content_backend`. Two instances because the content backend's
    /// images follow the document while the chrome's never do.
    #[must_use]
    pub const fn new(chrome_backend: B, content_backend: B) -> Self {
        Self {
            chrome_backend,
            content_backend,
            chrome: LayerSlot::Pending,
            chrome_stale: false,
            content: LayerSlot::Pending,
            retained: None,
            frame: None,
            present_failures: PresentFailures::NONE,
            system_fonts: None,
        }
    }

    /// Pages are styled with `fonts` for the system font keywords from now on.
    pub(crate) fn set_system_fonts(&mut self, fonts: Arc<dyn SystemFonts>) {
        self.system_fonts = Some(fonts);
    }

    /// Re-rasters the layers `damage` invalidated from `scene`, composes them
    /// and presents once.
    ///
    /// Without damage nothing is composed or presented ([`Presented::Unchanged`]);
    /// re-showing the last frame is [`Self::repaint`]'s job. Nothing is shown
    /// until both layers have been rastered at least once. Content damage with no document in the scene is dropped.
    ///
    /// Nothing here fails the caller (#236): a failure is logged and the frame
    /// goes out with what could be drawn. A chrome strip that failed is drawn
    /// again with the next damage of any kind, a failed page only with content
    /// damage.
    pub fn render<F: FontProvider + 'static, R: Presenter>(
        &mut self,
        damage: PendingDamage,
        scene: &Scene<'_, F>,
        presenter: &mut R,
    ) -> Rendered {
        if damage.is_empty() {
            return Rendered {
                presented: Presented::Unchanged,
                layout: Layout::Untouched,
                unscrolled: None,
            };
        }
        if damage.needs_chrome() || self.chrome_stale {
            trace_span!(target: PHASE, "chrome").in_scope(|| self.redraw_chrome(scene));
        }
        let mut unscrolled = None;
        let layout = if damage.needs_content() {
            trace_span!(target: PHASE, "relayout").in_scope(|| self.redraw_content(scene))
        } else {
            if damage.needs_scroll() {
                unscrolled =
                    trace_span!(target: PHASE, "scroll").in_scope(|| self.scroll_content(scene));
            }
            Layout::Untouched
        };
        Rendered {
            presented: self.present(scene, presenter),
            layout,
            unscrolled,
        }
    }

    /// How far the page in the content layer is scrolled.
    #[must_use]
    pub fn content_scroll(&self) -> ScrollOffset {
        self.retained
            .as_ref()
            .map_or(ScrollOffset::TOP_LEFT, |retained| retained.at)
    }

    /// The scrollbars beside the page in the content layer.
    #[must_use]
    pub fn content_bars(&self) -> ContentScroll {
        self.retained
            .as_ref()
            .map_or(ContentScroll::NONE, |retained| {
                retained.page.content_scroll(retained.at)
            })
    }

    /// Presents the last composed frame again, with no raster work.
    /// [`Presented::NotYet`] before the first frame. Serves `RedrawRequested`: a
    /// compositor expose/occlusion, the redraw winit re-arms once a Wayland
    /// surface that dropped the first present is finally configured, or a retry
    /// of a failed present.
    pub fn repaint<R: Presenter>(&mut self, presenter: &mut R) -> Presented {
        let Some(frame) = self.frame.as_ref() else {
            return Presented::NotYet;
        };
        match frame.present(presenter) {
            Ok(()) => {
                self.present_failures = PresentFailures::NONE;
                Presented::Shown
            }
            Err(error) => {
                tracing::error!(%error, "the frame could not be presented");
                Presented::Failed(self.present_failures.record())
            }
        }
    }

    fn redraw_chrome<F: FontProvider + 'static>(&mut self, scene: &Scene<'_, F>) {
        let rastered = self.raster_chrome(scene);
        self.chrome_stale = rastered.is_err();
        if let Err(error) = rastered {
            tracing::error!(%error, "the chrome could not be rastered");
            self.chrome = self.chrome.kept_or_blank(scene.chrome().size());
        }
    }

    fn redraw_content<F: FontProvider + 'static>(&mut self, scene: &Scene<'_, F>) -> Layout {
        self.raster_content(scene).unwrap_or_else(|error| {
            tracing::error!(%error, "the page could not be rastered");
            self.show_error_card(scene, &error);
            Layout::Failed
        })
    }

    /// Moves the content layer to the scene's offset. When neither the strips
    /// nor the whole layer can be drawn the last good pixels stay, and the
    /// offset they show is returned.
    fn scroll_content<F: FontProvider + 'static>(
        &mut self,
        scene: &Scene<'_, F>,
    ) -> Option<ScrollOffset> {
        let (Some(retained), Some(layer)) = (self.retained.as_mut(), self.content.layer()) else {
            return None;
        };
        let to = scene.content().scroll().settled(&retained.page).snapped();
        if to == retained.at {
            return None;
        }
        let backend = &mut self.content_backend;
        let drawn = retained.shifted(layer, to, backend).or_else(|error| {
            tracing::error!(%error, "a scrolled strip could not be rastered; redrawing the page");
            retained.drawn(to, Area::whole(retained.size), backend)
        });
        match drawn {
            Ok(layer) => {
                retained.at = to;
                self.content = LayerSlot::Raster(layer);
                None
            }
            Err(error) => {
                tracing::error!(%error, "the scrolled page could not be rastered");
                Some(retained.at)
            }
        }
    }

    /// Draws the error page into the content layer only: the document stays
    /// loaded, so the next content damage tries the real page again.
    fn show_error_card<F: FontProvider + 'static>(
        &mut self,
        scene: &Scene<'_, F>,
        cause: &AlloyError,
    ) {
        self.retained = None;
        let Some(size) = scene.content().size() else {
            self.content = LayerSlot::Empty;
            return;
        };
        let card = self
            .raster_error_card(scene, size, cause)
            .unwrap_or_else(|error| {
                tracing::error!(%error, "the error card could not be rastered");
                Layer::blank(size)
            });
        self.content = LayerSlot::Raster(card);
    }

    fn raster_error_card<F: FontProvider + 'static>(
        &mut self,
        scene: &Scene<'_, F>,
        size: LayerSize,
        cause: &AlloyError,
    ) -> Result<Layer, AlloyError> {
        let tree = error_page(&cause.to_string())?;
        let (framebuffer, _) = render_dom_with_links(
            &tree,
            StyleSheetSet::default(),
            &ImageStore::new(),
            size,
            scene.fonts(),
            &mut self.content_backend,
        )?;
        Ok(Layer::from_framebuffer(&framebuffer))
    }

    fn raster_chrome<F: FontProvider + 'static>(
        &mut self,
        scene: &Scene<'_, F>,
    ) -> Result<(), AlloyError> {
        let chrome = scene.chrome();
        let mut builder = DisplayListBuilder::new();
        let width = surface_length_to_au(chrome.size().width())?;
        OmniboxPainter::new(scene.fonts().as_ref())
            .with_theme(*chrome.theme())
            .paint(chrome.omnibox(), width.to_px(), &mut builder)?;
        paint_navigation(
            chrome.theme(),
            width,
            chrome.navigation(),
            chrome.highlight(),
            &mut builder,
        )?;
        let display_list = builder.build()?;

        let framebuffer = raster_frame(&mut self.chrome_backend, chrome.size(), &display_list)?;
        self.chrome = LayerSlot::Raster(Layer::from_framebuffer(&framebuffer));
        Ok(())
    }

    fn raster_content<F: FontProvider + 'static>(
        &mut self,
        scene: &Scene<'_, F>,
    ) -> Result<Layout, AlloyError> {
        let content = scene.content();
        let Some(document) = content.document() else {
            return Ok(Layout::Untouched);
        };
        let Some(size) = content.size() else {
            self.content = LayerSlot::Empty;
            self.retained = None;
            return Ok(Layout::NoRows);
        };
        let room = content.bars().map_or_else(
            || Gutter::from(size),
            |style| Gutter::new(size, style.theme.thickness()),
        );
        let styling =
            Styling::from(document.sheets().clone()).with_system_fonts(self.system_fonts.clone());
        let drawing = draw_page(
            document.tree(),
            styling,
            document.images(),
            room,
            scene.fonts(),
        )?;
        let size = drawing.size;
        let page = drawing.report.page();
        let at = content.scroll().settled(page).snapped();
        let retained = RetainedPage {
            page: page.clone(),
            display_list: drawing.display_list,
            at,
            size,
        };
        let framebuffer = trace_span!(target: PHASE, "raster").in_scope(|| {
            let backend = &mut self.content_backend;
            backend.bind_images(Arc::new(document.images().snapshot()));
            let back = |distance| Au::ZERO.saturating_sub(distance);
            let moved = retained.display_list.translated(back(at.x()), back(at.y()));
            raster_frame(backend, size, &moved)
        })?;
        let layer = trace_span!(target: PHASE, "convert")
            .in_scope(|| Layer::from_framebuffer(&framebuffer));
        self.content = LayerSlot::Raster(layer);
        self.retained = Some(retained);
        Ok(Layout::Done(drawing.report))
    }

    /// The scrollbar strips of the page in the content layer, if it has any.
    fn scrollbar_strips<F>(&mut self, scene: &Scene<'_, F>) -> Strips {
        let scroll = self.content_bars();
        let Some((style, full)) = scene.content().bars().zip(scene.content().size()) else {
            return Strips::default();
        };
        if scroll == ContentScroll::NONE {
            return Strips::default();
        }
        let backend = &mut self.chrome_backend;
        trace_span!(target: PHASE, "scrollbars")
            .in_scope(|| bars::strips(full, scroll, style, backend))
    }

    fn present<F, R: Presenter>(&mut self, scene: &Scene<'_, F>, presenter: &mut R) -> Presented {
        if self.content.is_pending() {
            return Presented::NotYet;
        }
        let strips = self.scrollbar_strips(scene);
        let Some(chrome) = self.chrome.layer() else {
            return Presented::NotYet;
        };
        let composed = trace_span!(target: PHASE, "compose").in_scope(|| {
            ComposedFrame::compose(chrome, self.content.layer(), &strips, scene.viewport())
        });
        match composed {
            Ok(frame) => self.frame = Some(frame),
            Err(error) => {
                tracing::error!(%error, "the layers could not be composed");
                return Presented::NotYet;
            }
        }
        self.repaint(presenter)
    }
}
