//! Render pipeline: parses HTML, computes styles, calculates layout, paints to
//! a display list, and rasterizes via the software CPU backend.
//!
//! [`render_dom`] is the reusable core both the headless PNG path (v0.5 I2,
//! [`render_html_to_png`]) and the native-window event loop
//! (v0.5 I4, [`crate::application::event_loop`]) build on — the only
//! difference between the two is what happens to the [`graphics::Framebuffer`]
//! it produces (encoded to a PNG file, or blitted to a live window).

use std::sync::Arc;

use browser::{
    ImageStore, LayoutReport, LinkTarget, LinkTargets, PageLayout, ScrollBars, ScrollLocks,
};
use css::{
    BlockLayout, CascadeResolver, DomSnapshot, FontBackedMeasurer, LayoutBoxTree, LayoutEngine,
    MonospaceMetrics, SnapshotId, StyleSheetSet, StyledTree, SystemFonts, TextMeasurer, UaCascade,
    ViewportConstraints,
};
use graphics::{
    Au, DisplayList, DisplayListBuilder, FontProvider, Framebuffer, GraphicsError, RenderBackend,
    Size, SoftwareCpuBackend, SurfaceSize, SyntheticFontProvider,
};
use tracing::trace_span;

use crate::application::bar_passes::{self, Gutter};
use crate::application::image_sizes::ImageSizes;
use crate::application::overflow_clip::OverflowClips;
use crate::application::page_facts::{page_size, scroll_locks, section_targets};
use crate::application::paint::paint_box_tree;
use crate::application::phase::PHASE;
use crate::application::runtime_font::RuntimeFontProvider;
use crate::error::AlloyError;

/// Sizing and layout configuration for headless HTML rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOptions {
    /// Viewport width in pixels.
    pub width: u32,
    /// Viewport height in pixels.
    pub height: u32,
}

impl RenderOptions {
    /// Default viewport width (800px).
    pub const DEFAULT_WIDTH: u32 = 800;
    /// Default viewport height (600px).
    pub const DEFAULT_HEIGHT: u32 = 600;
    /// Largest viewport width or height, in pixels.
    pub const MAXIMUM_DIMENSION: u32 = 16_384;
    /// Largest RGBA8 framebuffer a render may ask for (256 MiB). The side limit
    /// alone would still admit a 1 GiB frame (#242).
    pub const MAXIMUM_FRAMEBUFFER_BYTES: usize = 256 * 1024 * 1024;

    /// Creates new render options with the specified dimensions.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Converts width and height into a valid [`SurfaceSize`], or returns
    /// [`AlloyError::InvalidDimensions`] if either dimension is zero or above
    /// [`Self::MAXIMUM_DIMENSION`], or if the frame would take more than
    /// [`Self::MAXIMUM_FRAMEBUFFER_BYTES`].
    pub fn surface_size(&self) -> Result<SurfaceSize, AlloyError> {
        SurfaceSize::new(self.width, self.height)
            .filter(|size| Self::is_within_limits(*size))
            .ok_or(AlloyError::InvalidDimensions)
    }

    fn is_within_limits(size: SurfaceSize) -> bool {
        let longest_side = size.width().max(size.height());
        let frame_bytes = size
            .pixel_count()
            .and_then(|count| count.checked_mul(graphics::BYTES_PER_PIXEL));
        longest_side <= Self::MAXIMUM_DIMENSION
            && frame_bytes.is_some_and(|bytes| bytes <= Self::MAXIMUM_FRAMEBUFFER_BYTES)
    }
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width: Self::DEFAULT_WIDTH,
            height: Self::DEFAULT_HEIGHT,
        }
    }
}

/// Resolves the default font provider for runtime rendering — see
/// [`RuntimeFontProvider::resolve`].
#[must_use]
pub fn default_runtime_font_provider() -> Arc<RuntimeFontProvider> {
    Arc::new(RuntimeFontProvider::resolve())
}

/// Renders HTML source text to a PNG byte vector using the specified options and synthetic font.
pub fn render_html_to_png(html_str: &str, options: &RenderOptions) -> Result<Vec<u8>, AlloyError> {
    let surface_size = options.surface_size()?;
    let dom_tree = crate::application::html_parse::parse_html(html_str)?;
    let framebuffer = render_dom(
        &dom_tree,
        StyleSheetSet::default(),
        &ImageStore::new(),
        surface_size,
    )?;
    Ok(graphics::png::encode(&framebuffer))
}

/// Renders HTML source text to a PNG byte vector using a custom [`FontProvider`].
pub fn render_html_with_font_provider<F: FontProvider + 'static>(
    html_str: &str,
    options: &RenderOptions,
    font_provider: &Arc<F>,
) -> Result<Vec<u8>, AlloyError> {
    let surface_size = options.surface_size()?;
    let dom_tree = crate::application::html_parse::parse_html(html_str)?;
    let framebuffer = render_dom_with_font_provider(
        &dom_tree,
        StyleSheetSet::default(),
        &ImageStore::new(),
        surface_size,
        font_provider,
    )?;
    Ok(graphics::png::encode(&framebuffer))
}

/// Convenience function to render HTML with the given dimensions to PNG bytes.
pub fn run_render(source_html: &str, width: u32, height: u32) -> Result<Vec<u8>, AlloyError> {
    let options = RenderOptions::new(width, height);
    render_html_to_png(source_html, &options)
}

/// Renders an already-parsed document using the deterministic [`SyntheticFontProvider`].
///
/// `extra_sheets` is absorbed into the document's own `<style>`/`style=`
/// rules at `Origin::Author` precedence — how the v0.5 I4 event loop feeds in
/// a fetched `<link rel=stylesheet>` without `core/css` ever fetching
/// anything itself. `images` is what became of each discovered image: layout
/// sizes an `<img>` from it (a missing one is 0×0, or its `alt` text) and paint
/// draws only the decoded ones.
pub fn render_dom(
    dom_tree: &dom::DomTree,
    extra_sheets: StyleSheetSet,
    images: &ImageStore,
    surface_size: SurfaceSize,
) -> Result<Framebuffer, AlloyError> {
    let font_provider = Arc::new(SyntheticFontProvider::new());
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(&font_provider));
    let (framebuffer, _) = render_document(
        dom_tree,
        extra_sheets,
        images,
        surface_size,
        MonospaceMetrics::new(),
        &*font_provider,
        &mut backend,
    )?;
    Ok(framebuffer)
}

/// Renders an already-parsed document with a specified [`FontProvider`] and real font metrics.
pub fn render_dom_with_font_provider<F: FontProvider + 'static>(
    dom_tree: &dom::DomTree,
    extra_sheets: StyleSheetSet,
    images: &ImageStore,
    surface_size: SurfaceSize,
    font_provider: &Arc<F>,
) -> Result<Framebuffer, AlloyError> {
    // The headless entry points are their own composition root: the CLI render
    // path has no compositor to borrow a backend from.
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(font_provider));
    let (framebuffer, _) = render_dom_with_links(
        dom_tree,
        extra_sheets,
        images,
        surface_size,
        font_provider,
        &mut backend,
    )?;
    Ok(framebuffer)
}

/// Renders an already-parsed document with real font metrics, returning both
/// the rendered [`Framebuffer`] and clickable [`LinkTarget`]s.
pub fn render_dom_with_links<F: FontProvider + 'static>(
    dom_tree: &dom::DomTree,
    extra_sheets: StyleSheetSet,
    images: &ImageStore,
    surface_size: SurfaceSize,
    font_provider: &Arc<F>,
    backend: &mut impl RenderBackend,
) -> Result<(Framebuffer, LinkTargets), AlloyError> {
    // `FontBackedMeasurer` (core/css) still takes a trait object; the `Arc<F>`
    // coerces at this one boundary, so alloy names no `dyn` itself.
    let measured_fonts = Arc::clone(font_provider);
    let measurer = FontBackedMeasurer::new(measured_fonts);
    render_document(
        dom_tree,
        extra_sheets,
        images,
        surface_size,
        measurer,
        &**font_provider,
        backend,
    )
}

/// What the cascade styles a page with besides the document: the sheets fetched
/// for it and, in the window, the host's system fonts.
pub(crate) struct Styling {
    sheets: StyleSheetSet,
    system_fonts: Option<Arc<dyn SystemFonts>>,
}

impl Styling {
    pub(crate) fn with_system_fonts(self, system_fonts: Option<Arc<dyn SystemFonts>>) -> Self {
        Self {
            system_fonts,
            ..self
        }
    }

    fn cascade_resolver(system_fonts: Option<Arc<dyn SystemFonts>>) -> UaCascade {
        let cascade = UaCascade::new();
        match system_fonts {
            Some(fonts) => cascade.with_system_fonts(fonts),
            None => cascade,
        }
    }
}

/// Sheets alone: the headless paths, which never ask the host.
impl From<StyleSheetSet> for Styling {
    fn from(sheets: StyleSheetSet) -> Self {
        Self {
            sheets,
            system_fonts: None,
        }
    }
}

/// A laid-out and painted page, before any of it is rastered.
pub(crate) struct PageDrawing {
    pub(crate) display_list: DisplayList,
    pub(crate) report: LayoutReport,
    /// The page's viewport: the surface asked for, less any scrollbar strips.
    pub(crate) size: SurfaceSize,
}

/// Lays `dom_tree` out and paints it over the one `images` store: layout sizes
/// every `<img>` from it (ADR-0028) and paint draws what layout sized.
fn render_document(
    dom_tree: &dom::DomTree,
    extra_sheets: StyleSheetSet,
    images: &ImageStore,
    surface_size: SurfaceSize,
    measurer: impl TextMeasurer,
    fonts: &impl FontProvider,
    backend: &mut impl RenderBackend,
) -> Result<(Framebuffer, LinkTargets), AlloyError> {
    let drawing = draw_document(
        dom_tree,
        extra_sheets,
        images,
        surface_size,
        measurer,
        fonts,
    )?;
    let framebuffer = trace_span!(target: PHASE, "raster")
        .in_scope(|| raster(backend, images, surface_size, &drawing.display_list))?;
    let (links, _) = drawing.report.into_parts();
    Ok((framebuffer, links))
}

/// [`draw_document`] with real font metrics.
pub(crate) fn draw_page<F: FontProvider + 'static>(
    dom_tree: &dom::DomTree,
    styling: Styling,
    images: &ImageStore,
    surface_size: Gutter,
    font_provider: &Arc<F>,
) -> Result<PageDrawing, AlloyError> {
    // `FontBackedMeasurer` (core/css) still takes a trait object; the `Arc<F>`
    // coerces at this one boundary, so alloy names no `dyn` itself.
    let measured_fonts = Arc::clone(font_provider);
    let measurer = FontBackedMeasurer::new(measured_fonts);
    draw_document(
        dom_tree,
        styling,
        images,
        surface_size,
        measurer,
        &**font_provider,
    )
}

/// Cascade, layout and paint of `dom_tree` in a `surface_size` viewport, or in
/// what a [`Gutter`] leaves of one. The page is laid out
/// again, narrower, for each scrollbar it turns out to need (#468); `@media`
/// sees the whole width, strips included.
fn draw_document(
    dom_tree: &dom::DomTree,
    styling: impl Into<Styling>,
    images: &ImageStore,
    surface_size: impl Into<Gutter>,
    measurer: impl TextMeasurer,
    fonts: &impl FontProvider,
) -> Result<PageDrawing, AlloyError> {
    let room = surface_size.into();
    let surface_size = room.surface();
    let (snapshot, styled_tree) = trace_span!(target: PHASE, "cascade")
        .in_scope(|| cascade(dom_tree, styling.into(), surface_size))?;
    let LaidOutPage {
        box_tree,
        report,
        size,
    } = trace_span!(target: PHASE, "layout")
        .in_scope(|| lay_out(&snapshot, &styled_tree, images, room, measurer))?;
    let display_list =
        trace_span!(target: PHASE, "paint").in_scope(|| paint(&box_tree, &styled_tree, fonts))?;
    Ok(PageDrawing {
        display_list,
        report,
        size,
    })
}

/// The document's snapshot and the styles its sheets and `styling`'s give it
/// in a `surface_size` viewport.
fn cascade(
    dom_tree: &dom::DomTree,
    styling: Styling,
    surface_size: SurfaceSize,
) -> Result<(DomSnapshot, StyledTree), AlloyError> {
    let snapshot = css::snapshot(dom_tree, dom_tree.document());
    let mut sheets = css::collect_style_sheets(&snapshot);
    sheets.absorb(styling.sheets);
    let constraints = make_constraints(surface_size)?;
    // Discharge `@media` conditions against the real viewport before the
    // cascade: a `CascadeResolver` is handed no viewport by contract
    // (`PRD-007:56-60`) and silently skips any rule still carrying a
    // condition, so without this every `@media` block — supported or not —
    // never applied.
    let sheets = sheets.matching_viewport(&constraints);
    log_cascade_input(&sheets);
    let cascade = Styling::cascade_resolver(styling.system_fonts);
    let styled_tree = cascade.resolve(&snapshot, &sheets)?;
    Ok((snapshot, styled_tree))
}

/// The layout of a page, with the scrollbars it turned out to need.
struct LaidOutPage {
    box_tree: LayoutBoxTree,
    report: LayoutReport,
    /// The page's viewport, beside those bars.
    size: SurfaceSize,
}

fn lay_out(
    snapshot: &DomSnapshot,
    styled_tree: &StyledTree,
    images: &ImageStore,
    room: Gutter,
    measurer: impl TextMeasurer,
) -> Result<LaidOutPage, AlloyError> {
    let engine = BlockLayout::new(measurer).with_natural_sizes(ImageSizes::new(images));
    let locks = scroll_locks(styled_tree);
    let (pass, bars) =
        bar_passes::settle(|bars| lay_out_pass(&engine, styled_tree, room, locks, bars))?;
    let layout = PageLayout::new(
        pass.page,
        viewport_of(pass.size)?,
        locks,
        section_targets(&pass.box_tree, snapshot),
    )
    .with_bars(bars);
    let links = collect_link_targets(&pass.box_tree, styled_tree, snapshot);
    Ok(LaidOutPage {
        box_tree: pass.box_tree,
        report: LayoutReport::new(links, layout),
        size: pass.size,
    })
}

/// One layout of a page beside a given set of scrollbars.
struct LayoutPass {
    box_tree: LayoutBoxTree,
    page: Size,
    size: SurfaceSize,
}

/// Lays the page out beside `bars`, and answers the bars that layout calls for.
fn lay_out_pass(
    engine: &impl LayoutEngine,
    styled_tree: &StyledTree,
    room: Gutter,
    locks: ScrollLocks,
    bars: ScrollBars,
) -> Result<(LayoutPass, ScrollBars), AlloyError> {
    let size = room.beside(bars);
    let box_tree = engine.layout(styled_tree, &make_constraints(size)?)?;
    let page = page_size(&box_tree, styled_tree);
    let needed = room.bars_for(page, viewport_of(size)?, locks);
    let pass = LayoutPass {
        box_tree,
        page,
        size,
    };
    Ok((pass, needed))
}

fn paint(
    box_tree: &LayoutBoxTree,
    styled_tree: &StyledTree,
    fonts: &impl FontProvider,
) -> Result<DisplayList, AlloyError> {
    let mut builder = DisplayListBuilder::new();
    paint_box_tree(box_tree, styled_tree, fonts, &mut builder)?;
    Ok(builder.build()?)
}

/// The frame of `display_list`, with `images` as what it may draw.
fn raster(
    backend: &mut impl RenderBackend,
    images: &ImageStore,
    surface_size: SurfaceSize,
    display_list: &DisplayList,
) -> Result<Framebuffer, GraphicsError> {
    backend.bind_images(Arc::new(images.snapshot()));
    raster_frame(backend, surface_size, display_list)
}

fn viewport_of(size: SurfaceSize) -> Result<Size, AlloyError> {
    Size::new(
        surface_length_to_au(size.width())?,
        surface_length_to_au(size.height())?,
    )
    .ok_or(AlloyError::InvalidDimensions)
}

/// One whole frame on a long-lived backend. The frame is ended even when the
/// submit fails: a backend left recording refuses every later `begin_frame`,
/// which would turn one failed frame into all of them (#236). The submit's error
/// is the cause, so it wins over one from ending the frame.
pub(crate) fn raster_frame(
    backend: &mut impl RenderBackend,
    size: SurfaceSize,
    display_list: &DisplayList,
) -> Result<Framebuffer, GraphicsError> {
    backend.begin_frame(size)?;
    let submitted = backend.submit(display_list);
    let ended = backend.end_frame();
    submitted?;
    ended?;
    backend.read_back()
}

/// How much author CSS actually reached the cascade. `rules` is what survived
/// the v0.5 cut, `notes` is every rule / declaration / selector dropped on the
/// way — a real site whose sheets are mostly `::before` / `:not()` / grid
/// shows up here as `rules` near zero and `notes` in the hundreds. Visible at
/// `ALLOY_LOG=alloy=debug`; the per-note reasons at `alloy=trace`.
fn log_cascade_input(sheets: &StyleSheetSet) {
    tracing::debug!(
        rules = sheets.rules().count(),
        notes = sheets.notes().len(),
        "css cascade input"
    );
    for note in sheets.notes().iter() {
        tracing::trace!(note = %note, "css parse recovery");
    }
}

fn collect_link_targets(
    box_tree: &LayoutBoxTree,
    styled_tree: &StyledTree,
    snapshot: &DomSnapshot,
) -> LinkTargets {
    // A link cut away by `overflow` is not clickable either (#55).
    let clips = OverflowClips::new(box_tree, styled_tree);
    let mut targets = Vec::new();
    for laid_out in box_tree.boxes_in_document_order() {
        let Some(region) = clips.visible_part(laid_out).filter(|part| !part.is_empty()) else {
            continue;
        };
        let mut current_id = document_node(styled_tree, laid_out.node());
        while let Some(id) = current_id {
            let Some(node) = snapshot.node(id) else {
                break;
            };
            if node.tag_str() == Some("a")
                && let Some(href) = node.attribute("href")
            {
                targets.push(LinkTarget::new(region, href));
                break;
            }
            current_id = node.parent();
        }
    }
    targets.into_iter().collect()
}

/// The document node `id` stands for: a generated node's is that of its
/// nearest ancestor the document has.
fn document_node(styled_tree: &StyledTree, id: SnapshotId) -> Option<SnapshotId> {
    let mut node = styled_tree.node(id)?;
    while node.is_generated() {
        node = styled_tree.node(node.parent()?)?;
    }
    Some(node.node())
}

fn make_constraints(surface_size: SurfaceSize) -> Result<ViewportConstraints, AlloyError> {
    let width_au = surface_length_to_au(surface_size.width())?;
    let height_au = surface_length_to_au(surface_size.height())?;
    Ok(ViewportConstraints::new(width_au, height_au))
}

/// A surface edge in whole pixels as app units, or
/// [`AlloyError::InvalidDimensions`] when it overflows the `Au` envelope.
pub(crate) fn surface_length_to_au(pixels: u32) -> Result<Au, AlloyError> {
    Au::from_surface_length(pixels).ok_or(AlloyError::InvalidDimensions)
}
