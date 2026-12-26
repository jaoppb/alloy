//! [`SoftwareCpuBackend`] — the CPU rasterizer, and the reference every other
//! tier is measured against (`PRD-005:57`, roadmap point `I6`).
//!
//! Always available: no GPU, no driver, no window. That is what makes the tier
//! cascade's last rung real and **C-17** (`PRD-005:90`) meaningful, and what
//! lets the golden-image gate run on a CI runner with no display.
//!
//! ## What it implements, and what it refuses
//!
//! `DrawRect` (with rounded corners), `PushClip`/`PopClip`,
//! `PushOpacity`/`PopOpacity`, and (v0.5 B3) `DrawText`. `DrawImage` and
//! `DrawPath` report [`GraphicsError::Unsupported`] naming the command — the
//! contract is whole from `F4`, the implementation is incremental (v0.3 report
//! §2.3).
//!
//! ## `DrawText` (v0.5 B3)
//!
//! The backend never touches a font file or a curve — it holds an `Arc<F>`
//! bound to [`FontProvider`](crate::application::FontProvider) and blits the
//! [`GlyphBitmap`](crate::domain::font::GlyphBitmap) each glyph resolves to,
//! the same clip/opacity/blend pipeline `DrawRect` already uses. A glyph whose
//! [`glyph_bounds`](crate::application::FontProvider::glyph_bounds) fall outside
//! the surface or the clip is never rasterized (#436). `F` defaults
//! to [`SyntheticFontProvider`] — deterministic, no filesystem — so every
//! existing caller keeps working without naming a font provider or a type
//! parameter; [`Self::with_font_provider`] swaps in a real one, monomorphized
//! rather than boxed.
//!
//! [`SyntheticFontProvider`]: crate::infrastructure::font::SyntheticFontProvider
//!
//! ## Opacity is a group (#55)
//!
//! A `PushOpacity` scope with two or more draws is composited as one group, so
//! overlapping content inside it does not show through itself. A scope with one
//! draw, or one that does not fit the [`LayerBudget`], fades its draws instead.

mod clip;
mod image;
mod layers;
mod raster;
mod ring;

use std::sync::Arc;

use crate::application::ports::RenderBackend;
use crate::application::{FontProvider, ImageProvider};
use crate::domain::color::{Color, Opacity};
use crate::domain::command::DisplayCommand;
use crate::domain::display_list::DisplayList;
use crate::domain::error::{FrameOperation, FrameState, GraphicsError};
use crate::domain::font::{FontId, FontSize, GlyphBitmap, GlyphId, GlyphRun};
use crate::domain::framebuffer::Framebuffer;
use crate::domain::geometry::{Point, Rect, Size, SurfaceSize};
use crate::domain::image::ImageId;
use crate::domain::tier::BackendTier;
use crate::domain::unit::{AU_PER_PX, Au};
use crate::infrastructure::font::SyntheticFontProvider;
use crate::infrastructure::image::EmptyImageProvider;

use clip::ClipStack;
pub use layers::LayerBudget;
use layers::{GroupPlan, OpacityGroups};

/// The colour a frame starts as: opaque white, the default canvas of a page.
const CANVAS: Color = Color::WHITE;

/// A glyph mask wider or taller than this is filled only where it is seen, and
/// is not cached (#57).
const WHOLE_GLYPH_SIDE: Au = Au::from_raw(256 * AU_PER_PX);

/// A CPU rasterizer with a clip stack, an opacity stack, a bound font
/// provider (v0.5 B3), and an image provider (v0.5 Phase X).
pub struct SoftwareCpuBackend<F: FontProvider = SyntheticFontProvider> {
    state: FrameState,
    frame: Option<Framebuffer>,
    clips: ClipStack,
    groups: OpacityGroups,
    fonts: Arc<F>,
    images: Arc<dyn ImageProvider>,
}

impl<F: FontProvider> core::fmt::Debug for SoftwareCpuBackend<F> {
    // `FontProvider` carries no `Debug` bound (a port trait, not a
    // diagnostic one); the bound font is omitted instead of deriving, the
    // same choice `TtfParserProvider`'s own `Debug` makes.
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("SoftwareCpuBackend")
            .field("state", &self.state)
            .field("frame", &self.frame)
            .field("clips", &self.clips)
            .field("groups", &self.groups)
            .finish_non_exhaustive()
    }
}

impl SoftwareCpuBackend<SyntheticFontProvider> {
    /// A backend with the deterministic [`SyntheticFontProvider`] bound — what
    /// every golden and conformance test wants, and a safe default for any
    /// caller that has not registered a real font.
    #[must_use]
    pub fn new() -> Self {
        Self::with_font_provider(Arc::new(SyntheticFontProvider::new()))
    }

    /// A backend bound to `images` with the default synthetic font provider.
    #[must_use]
    pub fn with_image_provider(images: Arc<dyn ImageProvider>) -> Self {
        Self::with_providers(Arc::new(SyntheticFontProvider::new()), images)
    }
}

impl<F: FontProvider> SoftwareCpuBackend<F> {
    /// A backend bound to `fonts` — e.g. a [`TtfParserProvider`] or
    /// [`SystemFontProvider`] with real faces registered.
    ///
    /// [`TtfParserProvider`]: crate::infrastructure::font::TtfParserProvider
    /// [`SystemFontProvider`]: crate::infrastructure::font::SystemFontProvider
    #[must_use]
    pub fn with_font_provider(fonts: Arc<F>) -> Self {
        Self::with_providers(fonts, Arc::new(EmptyImageProvider))
    }

    /// A backend bound to both `fonts` and `images`.
    #[must_use]
    pub fn with_providers(fonts: Arc<F>, images: Arc<dyn ImageProvider>) -> Self {
        Self {
            state: FrameState::Idle,
            frame: None,
            clips: ClipStack::default(),
            groups: OpacityGroups::new(LayerBudget::default()),
            fonts,
            images,
        }
    }

    /// The same backend, saving at most `budget` bytes for opacity groups.
    #[must_use]
    pub const fn with_layer_budget(mut self, budget: LayerBudget) -> Self {
        self.groups.set_budget(budget);
        self
    }

    /// Opens an opacity scope as `plan` says to composite it.
    fn push_opacity(&mut self, plan: GroupPlan, opacity: Opacity) {
        if let Some(frame) = self.frame.as_ref() {
            self.groups.push(frame, plan, opacity);
        }
    }

    fn pop_opacity(&mut self) {
        if let Some(frame) = self.frame.as_mut() {
            self.groups.pop(frame);
        }
    }

    /// Rasterizes one command into the frame in progress.
    fn draw(&mut self, command: &DisplayCommand) -> Result<(), GraphicsError> {
        match command {
            DisplayCommand::DrawRect {
                rect,
                color,
                corner_radius,
            } => self.fill_rect(*rect, *color, *corner_radius),
            DisplayCommand::StrokeRect {
                rect,
                color,
                corner_radius,
                width,
            } => self.stroke_rect(*rect, *color, (*corner_radius, *width)),
            DisplayCommand::DrawText {
                glyphs,
                color,
                font,
                size,
            } => self.draw_text(glyphs, *color, (*font, *size)),
            DisplayCommand::DrawImage {
                image,
                source,
                destination,
            } => self.draw_image(*image, *source, *destination),
            DisplayCommand::PushClip { region } => {
                self.clips.push(*region);
                Ok(())
            }
            DisplayCommand::PopClip => {
                self.clips.pop();
                Ok(())
            }
            DisplayCommand::PopOpacity => {
                self.pop_opacity();
                Ok(())
            }
            other => Err(GraphicsError::Unsupported {
                tier: BackendTier::Software,
                command: other.kind(),
            }),
        }
    }

    /// Rasterizes one decoded image, scaled into `destination`.
    fn draw_image(
        &mut self,
        image: ImageId,
        source: Rect,
        destination: Rect,
    ) -> Result<(), GraphicsError> {
        let image_buf = self.images.get(image)?;
        let opacity = self.groups.fade();
        let Some(area) = self.clips.clipped(destination) else {
            return Ok(());
        };
        let Some(frame) = self.frame.as_mut() else {
            return Err(GraphicsError::FrameOutOfOrder {
                attempted: FrameOperation::Submit,
                state: self.state,
            });
        };
        image::paint_image(frame, area, destination, source, &image_buf, opacity);
        Ok(())
    }

    /// Fills `rect` with `color`, clipped and attenuated by the current state.
    fn fill_rect(&mut self, rect: Rect, color: Color, radius: Au) -> Result<(), GraphicsError> {
        let source = color.faded(self.groups.fade());
        let Some(area) = self.clips.clipped(rect) else {
            return Ok(());
        };
        let Some(frame) = self.frame.as_mut() else {
            return Err(GraphicsError::FrameOutOfOrder {
                attempted: FrameOperation::Submit,
                state: self.state,
            });
        };
        paint_rect(frame, area, rect, source, radius);
        Ok(())
    }

    /// Fills what `rect` covers outside its own inset by `width`.
    fn stroke_rect(
        &mut self,
        rect: Rect,
        color: Color,
        (radius, width): (Au, Au),
    ) -> Result<(), GraphicsError> {
        let source = color.faded(self.groups.fade());
        let Some(area) = self.clips.clipped(rect) else {
            return Ok(());
        };
        let Some(frame) = self.frame.as_mut() else {
            return Err(GraphicsError::FrameOutOfOrder {
                attempted: FrameOperation::Submit,
                state: self.state,
            });
        };
        ring::paint_ring(frame, area, (rect, radius), width, source);
        Ok(())
    }

    /// Rasterizes every glyph in `glyphs`, tinted by `color`.
    fn draw_text(
        &mut self,
        glyphs: &GlyphRun,
        color: Color,
        (font, size): (FontId, FontSize),
    ) -> Result<(), GraphicsError> {
        for instance in glyphs {
            let Some(bounds) = self.fonts.glyph_bounds(font, instance.glyph(), size)? else {
                continue;
            };
            let Some(seen) = self.visible_part(bounds, instance.position()) else {
                continue;
            };
            let bitmap = self.mask_of((font, size), instance.glyph(), (bounds, seen))?;
            if bitmap.is_empty() {
                continue;
            }
            self.blit_glyph(&bitmap, instance.position(), color)?;
        }
        Ok(())
    }

    /// What of a glyph with `bounds`, drawn at `pen`, survives the surface and
    /// the clips, relative to `pen` — answered from the bounds, so a hidden
    /// glyph is never rasterized (#436). The same intersection
    /// [`Self::blit_glyph`] applies, so skipping changes no pixel.
    fn visible_part(&self, bounds: Rect, pen: Point) -> Option<Rect> {
        let origin = pen.translated(bounds.min_x(), bounds.min_y());
        let seen = self.clips.clipped(Rect::new(origin, bounds.size()))?;
        let back = |value: Au| Au::ZERO.saturating_sub(value);
        Some(seen.translated(back(pen.horizontal()), back(pen.vertical())))
    }

    /// The mask to blit: the whole one, or for a glyph too large the part that
    /// is `seen`.
    fn mask_of(
        &self,
        (font, size): (FontId, FontSize),
        glyph: GlyphId,
        (bounds, seen): (Rect, Rect),
    ) -> Result<GlyphBitmap, GraphicsError> {
        let size_of_mask = bounds.size();
        if size_of_mask.width() <= WHOLE_GLYPH_SIDE && size_of_mask.height() <= WHOLE_GLYPH_SIDE {
            return self.fonts.rasterize(font, glyph, size);
        }
        self.fonts.rasterize_within(font, glyph, size, seen)
    }

    /// Blits one already-rasterized glyph at `pen` (its baseline position),
    /// clipped and attenuated by the current state — the same pipeline
    /// [`Self::fill_rect`] uses.
    fn blit_glyph(
        &mut self,
        bitmap: &GlyphBitmap,
        pen: Point,
        color: Color,
    ) -> Result<(), GraphicsError> {
        let origin = pen.translated(bitmap.bearing().horizontal(), bitmap.bearing().vertical());
        let Some(bounds) = glyph_bounds(origin, bitmap) else {
            return Ok(());
        };
        let source = color.faded(self.groups.fade());
        let Some(area) = self.clips.clipped(bounds) else {
            return Ok(());
        };
        let Some(frame) = self.frame.as_mut() else {
            return Err(GraphicsError::FrameOutOfOrder {
                attempted: FrameOperation::Submit,
                state: self.state,
            });
        };
        paint_glyph(frame, &self.clips, area, origin, bitmap, source);
        Ok(())
    }

    /// Refuses `attempted` unless the backend is in `required`.
    fn require(
        &self,
        attempted: FrameOperation,
        required: FrameState,
    ) -> Result<(), GraphicsError> {
        if self.state == required {
            return Ok(());
        }
        Err(GraphicsError::FrameOutOfOrder {
            attempted,
            state: self.state,
        })
    }
}

/// The whole surface as a rectangle, for clipping a fill to the buffer.
fn surface_bounds(size: SurfaceSize) -> Option<Rect> {
    let width = Au::from_whole_px(i32::try_from(size.width()).ok()?)?;
    let height = Au::from_whole_px(i32::try_from(size.height()).ok()?)?;
    Some(Rect::new(Point::ORIGIN, Size::new(width, height)?))
}

/// Blends `source` into every pixel `area` touches.
///
/// `area` is the clipped region that bounds the loop; `shape` is the *original*
/// rectangle, because coverage and corner rounding must be measured against the
/// shape the author asked for, not against the clip that happens to cut it.
fn paint_rect(frame: &mut Framebuffer, area: Rect, shape: Rect, source: Color, radius: Au) {
    let (first_column, last_column) =
        raster::pixel_range(area.min_x(), area.max_x(), frame.width());
    let (first_row, last_row) = raster::pixel_range(area.min_y(), area.max_y(), frame.height());
    for row in first_row..last_row {
        for column in first_column..last_column {
            paint_pixel(frame, area, shape, source, radius, column, row);
        }
    }
}

/// Blends one pixel, if any of it is covered.
fn paint_pixel(
    frame: &mut Framebuffer,
    area: Rect,
    shape: Rect,
    source: Color,
    radius: Au,
    column: u32,
    row: u32,
) {
    let clipped = raster::rect_coverage(area, column, row);
    if clipped == 0 {
        return;
    }
    let rounded = raster::corner_coverage(shape, radius, column, row);
    let coverage = scale_by_full(clipped, rounded);
    let Some(destination) = frame.pixel(column, row) else {
        return;
    };
    frame.set_pixel(
        column,
        row,
        raster::blend_over(destination, source, coverage),
    );
}

/// Combines two `0..=4096` coverages into one.
fn scale_by_full(first: u32, second: u32) -> u32 {
    first
        .saturating_mul(second)
        .checked_div(raster::FULL_COVERAGE)
        .unwrap_or(0)
}

impl Default for SoftwareCpuBackend<SyntheticFontProvider> {
    fn default() -> Self {
        Self::new()
    }
}

/// The rectangle `bitmap` occupies on the surface, top-left at `origin`.
fn glyph_bounds(origin: Point, bitmap: &GlyphBitmap) -> Option<Rect> {
    let width = Au::from_whole_px(i32::try_from(bitmap.width()).ok()?)?;
    let height = Au::from_whole_px(i32::try_from(bitmap.height()).ok()?)?;
    Some(Rect::new(origin, Size::new(width, height)?))
}

/// The whole-pixel index `value` falls in.
fn pixel_index(value: Au) -> i64 {
    i64::from(value.raw()).div_euclid(i64::from(AU_PER_PX))
}

/// Blits `bitmap`'s coverage into `frame`, over the pixels of `area`, tinted by
/// `source` and cut by `clips` at their exact edges. `origin` is `bitmap`'s unclipped top-left corner, needed to map a
/// destination pixel back to a bitmap cell.
fn paint_glyph(
    frame: &mut Framebuffer,
    clips: &ClipStack,
    area: Rect,
    origin: Point,
    bitmap: &GlyphBitmap,
    source: Color,
) {
    let (first_column, last_column) =
        raster::pixel_range(area.min_x(), area.max_x(), frame.width());
    let (first_row, last_row) = raster::pixel_range(area.min_y(), area.max_y(), frame.height());
    let origin_column = pixel_index(origin.horizontal());
    let origin_row = pixel_index(origin.vertical());
    // Asked once per glyph: most glyphs are cut by no clip (#480).
    let whole = clips.leaves_whole((first_column, last_column), (first_row, last_row));
    for row in first_row..last_row {
        for column in first_column..last_column {
            let clipped = clip_coverage(clips, whole, (column, row));
            paint_glyph_pixel(
                frame,
                clipped,
                (origin_column, origin_row),
                bitmap,
                source,
                (column, row),
            );
        }
    }
}

/// What the clips let through of a glyph's pixel: all of it when no clip edge
/// crosses the glyph.
fn clip_coverage(clips: &ClipStack, whole: bool, (column, row): (u32, u32)) -> u32 {
    if whole {
        return raster::FULL_COVERAGE;
    }
    clips.coverage(column, row)
}

/// Blends one destination pixel against the bitmap cell it maps to, if any of
/// it is covered.
fn paint_glyph_pixel(
    frame: &mut Framebuffer,
    clipped: u32,
    (origin_column, origin_row): (i64, i64),
    bitmap: &GlyphBitmap,
    source: Color,
    (column, row): (u32, u32),
) {
    let Some(cell_column) = bitmap_cell(column, origin_column) else {
        return;
    };
    let Some(cell_row) = bitmap_cell(row, origin_row) else {
        return;
    };
    let coverage_byte = bitmap.coverage_at(cell_column, cell_row);
    if coverage_byte == 0 {
        return;
    }
    let coverage = scale_by_full(scale_byte_to_full(coverage_byte), clipped);
    let Some(destination) = frame.pixel(column, row) else {
        return;
    };
    frame.set_pixel(
        column,
        row,
        raster::blend_over(destination, source, coverage),
    );
}

/// `destination_pixel - origin_pixel`, as a bitmap cell index — `None` when
/// the destination pixel lies before the bitmap's own origin.
fn bitmap_cell(destination: u32, origin: i64) -> Option<u32> {
    i64::from(destination)
        .checked_sub(origin)
        .and_then(|value| u32::try_from(value).ok())
}

/// Rescales a `0..=255` byte coverage onto `0..=4096`.
fn scale_byte_to_full(byte: u8) -> u32 {
    u32::from(byte)
        .saturating_mul(raster::FULL_COVERAGE)
        .checked_div(u32::from(u8::MAX))
        .unwrap_or(0)
}

impl<F: FontProvider> RenderBackend for SoftwareCpuBackend<F> {
    fn tier(&self) -> BackendTier {
        BackendTier::Software
    }

    fn bind_images(&mut self, images: Arc<dyn ImageProvider>) {
        self.images = images;
    }

    fn begin_frame(&mut self, size: SurfaceSize) -> Result<(), GraphicsError> {
        // Valid from `Idle` and from `Presented`: a backend is reusable, and a
        // new frame after a read-back is the normal case. Only a nested frame is
        // refused.
        if self.state == FrameState::Recording {
            return Err(GraphicsError::FrameOutOfOrder {
                attempted: FrameOperation::BeginFrame,
                state: self.state,
            });
        }
        self.frame = Some(Framebuffer::filled(size, CANVAS).ok_or(
            GraphicsError::ReadbackFailed {
                tier: BackendTier::Software,
            },
        )?);
        self.clips.clear();
        self.groups.clear();
        if let Some(bounds) = surface_bounds(size) {
            self.clips.push(bounds);
        }
        self.state = FrameState::Recording;
        Ok(())
    }

    fn submit(&mut self, list: &DisplayList) -> Result<(), GraphicsError> {
        self.require(FrameOperation::Submit, FrameState::Recording)?;
        let mut plans = layers::plan_groups(list, &self.clips, self.fonts.as_ref())?.into_iter();
        for command in list {
            let DisplayCommand::PushOpacity { opacity } = command else {
                self.draw(command)?;
                continue;
            };
            let plan = plans.next().unwrap_or(GroupPlan::Fade);
            self.push_opacity(plan, *opacity);
        }
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), GraphicsError> {
        self.require(FrameOperation::EndFrame, FrameState::Recording)?;
        self.state = FrameState::Presented;
        Ok(())
    }

    fn read_back(&self) -> Result<Framebuffer, GraphicsError> {
        self.require(FrameOperation::ReadBack, FrameState::Presented)?;
        self.frame.clone().ok_or(GraphicsError::ReadbackFailed {
            tier: BackendTier::Software,
        })
    }
}
