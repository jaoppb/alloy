//! [`TtfParserProvider`] — a [`FontProvider`] backed by real font files, parsed
//! by `ttf-parser` (`unsafe`-free, `ADR-0018` row 1 — see `Cargo.toml`).
//!
//! Registration is a consuming builder (`with_face`), so the set of faces is
//! immutable once built, and a bad registration is refused at build time rather
//! than discovered mid-render. Each face is parsed there, once, and kept as an
//! [`OwnedFace`].
//!
//! Rasterized glyphs are memoized in a [`GlyphCache`] behind a `Mutex`, so
//! every backend sharing one provider shares the bitmaps, frame after frame.
//! Glyph bounds are memoized there too, since every draw asks for them.
//!
//! ## Determinism, and where floating point is allowed
//!
//! `ADR-0016` keeps *layout* geometry in exact integer [`Au`]. A glyph outline
//! is Bézier curves in font-design units, and there is no exact-integer way to
//! flatten a curve or fill a polygon — every real rasterizer uses floating
//! point here. What `ADR-0016` actually requires is *reproducibility*, and
//! plain IEEE 754 `f32` arithmetic (`+ - * /`, no transcendental functions, no
//! fused-multiply-add) already gives that on every target this workspace
//! builds for. So this module uses `f32` for curve flattening and the
//! point-in-polygon fill, and nowhere else in `core/graphics`.

use core::fmt;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use owned_ttf_parser::{AsFaceRef, OwnedFace};
use ttf_parser::{Face, GlyphId as TtfGlyphId, OutlineBuilder};

use crate::application::FontProvider;
use crate::domain::error::GraphicsError;
use crate::domain::font::{
    DecorationMetrics, FaceMetrics, FontId, FontSize, GlyphBitmap, GlyphId, LineMetrics,
};
use crate::domain::font_request::FontRequest;
use crate::domain::geometry::{Point, Rect, Size};
use crate::domain::unit::Au;
use crate::infrastructure::font::glyph_cache::{GlyphCache, GlyphKey};
use crate::infrastructure::font::window::CellWindow;

/// How many straight segments a curve is flattened into. Fixed, so the answer
/// is a pure function of the outline — the same reasoning `raster.rs`'s
/// `CORNER_SAMPLES` uses for arcs.
const CURVE_STEPS: u8 = 8;

/// Samples per axis when testing whether a pixel lies inside the outline —
/// mirrors `raster::CORNER_SAMPLES`.
const GLYPH_SAMPLES: u8 = 4;

/// `u32` to `f32` for glyph-space pixel coordinates.
///
/// Glyph bitmaps are at most a few hundred pixels per side (`FaceMetrics` and
/// `GraphicsError::LimitExceeded`-free by construction — no font this crate
/// registers has an absurd point size), so the conversion never loses
/// precision; that is what makes this the one place these numeric-narrowing
/// lints are waived, instead of the general case they guard against.
#[allow(clippy::as_conversions, clippy::cast_precision_loss)]
const fn pixels_to_f32(value: u32) -> f32 {
    value as f32
}

/// The inverse of [`pixels_to_f32`], for turning a computed bitmap extent back
/// into a pixel count. `value` is a non-negative, finite glyph bounding-box
/// dimension in pixels (checked by the caller), bounded the same way — see
/// [`pixels_to_f32`].
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
const fn f32_to_pixels(value: f32) -> u32 {
    value as u32
}

/// A [`FontProvider`] over real, `ttf-parser`-parsed font files.
#[derive(Default)]
pub struct TtfParserProvider {
    faces: BTreeMap<FontId, OwnedFace>,
    rasterizer: Rasterizer,
}

/// The glyph cache over whatever face a provider hands it, shared by the
/// adapters that draw real outlines.
#[derive(Default)]
pub(super) struct Rasterizer {
    glyphs: Mutex<GlyphCache>,
}

impl Rasterizer {
    pub(super) fn rasterize(&self, face: &Face<'_>, key: GlyphKey) -> GlyphBitmap {
        let cached = self.cache().get(key);
        if let Some(bitmap) = cached {
            return bitmap;
        }
        let (_, size, glyph) = key;
        let bitmap = rasterize_glyph(face, glyph, size.au());
        self.cache().insert(key, &bitmap);
        bitmap
    }

    pub(super) fn bounds(&self, face: &Face<'_>, key: GlyphKey) -> Option<Rect> {
        let (_, size, glyph) = key;
        self.cache().bounds_or_measure(key, || {
            glyph_placement(face, glyph, size.au()).and_then(Placement::bounds)
        })
    }

    /// The glyph cache. A panic elsewhere cannot leave it wrong enough to
    /// matter — it only memoizes — so a poisoned lock is still used.
    fn cache(&self) -> MutexGuard<'_, GlyphCache> {
        self.glyphs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for TtfParserProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TtfParserProvider")
            .field("registered", &self.faces.len())
            .finish_non_exhaustive()
    }
}

impl TtfParserProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `data` (a whole font-file's bytes) under `id`. Refuses `data` `ttf-parser` cannot parse, rather
    /// than deferring the failure to the first `rasterize` call.
    pub fn with_face(mut self, id: FontId, data: Vec<u8>) -> Result<Self, GraphicsError> {
        let face = OwnedFace::from_vec(data, 0)
            .map_err(|_parse_error| GraphicsError::FontUnavailable { font: id })?;
        self.faces.insert(id, face);
        // `id` may have named another face, whose bitmaps must not survive it.
        self.rasterizer.cache().clear();
        Ok(self)
    }

    /// How many glyph outlines have been rasterized so far; a cached glyph
    /// does not count again.
    #[must_use]
    pub fn rasterized_glyphs(&self) -> u64 {
        self.rasterizer.cache().rasterized()
    }

    fn face_for(&self, id: FontId) -> Result<&Face<'_>, GraphicsError> {
        self.faces
            .get(&id)
            .map(AsFaceRef::as_face_ref)
            .ok_or(GraphicsError::FontUnavailable { font: id })
    }
}

/// The registered faces, the lowest id first: what a request selects is the
/// first of them, having no names to choose by.
impl FontProvider for TtfParserProvider {
    fn face(&self, _request: &FontRequest) -> Result<FontId, GraphicsError> {
        self.faces
            .keys()
            .next()
            .copied()
            .ok_or(GraphicsError::FontUnavailable {
                font: FontId::new(0),
            })
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        let having = self
            .faces
            .iter()
            .find(|(_, face)| face.as_face_ref().glyph_index(character).is_some());
        having.map_or_else(|| self.face(request), |(id, _)| Ok(*id))
    }

    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        let face = self.face_for(font)?;
        Ok(self.rasterizer.rasterize(face, (font, size, glyph)))
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        let face = self.face_for(font)?;
        Ok(rasterize_window(face, glyph, size.au(), area))
    }

    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        let face = self.face_for(font)?;
        Ok(self.rasterizer.bounds(face, (font, size, glyph)))
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        Ok(face_metrics(self.face_for(font)?, size.au()))
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        Ok(glyph_of(self.face_for(font)?, character))
    }

    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        Ok(advance_of(self.face_for(font)?, glyph, size.au()))
    }
}

pub(super) fn glyph_of(face: &Face<'_>, character: char) -> GlyphId {
    face.glyph_index(character)
        .map_or(GlyphId::NOTDEF, |ttf_id| GlyphId::new(ttf_id.0))
}

pub(super) fn advance_of(face: &Face<'_>, glyph: GlyphId, size: Au) -> Au {
    let Some(scale) = units_per_em_scale(face, size) else {
        return Au::ZERO;
    };
    let font_units = face.glyph_hor_advance(TtfGlyphId(glyph.get())).unwrap_or(0);
    scaled_au(f32::from(font_units), scale)
}

fn units_per_em_scale(face: &Face<'_>, size: Au) -> Option<f32> {
    let units_per_em = f32::from(face.units_per_em());
    if units_per_em <= 0.0 {
        return None;
    }
    Some(size.to_px().get() / units_per_em)
}

pub(super) fn face_metrics(face: &Face<'_>, size: Au) -> FaceMetrics {
    let Some(scale) = units_per_em_scale(face, size) else {
        return FaceMetrics::default();
    };
    let ascent = scaled_au(f32::from(face.ascender()), scale);
    let descent = scaled_au(f32::from(face.descender()).abs(), scale);
    let line_gap = scaled_au(f32::from(face.line_gap()), scale);
    // `post` counts an underline upwards from the baseline, `OS/2` a
    // strike-through: ours counts an underline downwards.
    let underline = face.underline_metrics().map(|line| {
        let position = scaled_au(-f32::from(line.position), scale);
        LineMetrics::new(position, scaled_au(f32::from(line.thickness), scale))
    });
    let strikeout = face.strikeout_metrics().map(|line| {
        let position = scaled_au(f32::from(line.position), scale);
        LineMetrics::new(position, scaled_au(f32::from(line.thickness), scale))
    });
    let decorations = DecorationMetrics::new(FontSize::new(size), underline, strikeout);
    FaceMetrics::new(ascent, descent, line_gap, decorations)
}

fn scaled_au(font_units: f32, scale: f32) -> Au {
    let pixels = font_units * scale;
    if !pixels.is_finite() {
        return Au::ZERO;
    }
    Au::from_px(crate::domain::unit::Px::new(pixels)).unwrap_or(Au::ZERO)
}

/// The whole mask of `glyph`.
fn rasterize_glyph(face: &Face<'_>, glyph: GlyphId, size: Au) -> GlyphBitmap {
    let Some((outline, placement)) = scaled_outline(face, glyph, size) else {
        return GlyphBitmap::empty();
    };
    let window = CellWindow::whole(placement.width, placement.height);
    fill_outline(&outline, placement, window)
}

/// The part of `glyph`'s mask that meets `area`.
pub(super) fn rasterize_window(
    face: &Face<'_>,
    glyph: GlyphId,
    size: Au,
    area: Rect,
) -> GlyphBitmap {
    let Some((outline, placement)) = scaled_outline(face, glyph, size) else {
        return GlyphBitmap::empty();
    };
    let Some(window) = placement
        .bounds()
        .and_then(|bounds| CellWindow::meeting(bounds, area))
    else {
        return GlyphBitmap::empty();
    };
    fill_outline(&outline, placement, window)
}

/// The edges of `glyph`'s outline in pixels, and where its mask sits.
fn scaled_outline(face: &Face<'_>, glyph: GlyphId, size: Au) -> Option<(Vec<Edge>, Placement)> {
    let scale = units_per_em_scale(face, size).filter(|_| !size.is_zero())?;
    let mut collector = OutlineCollector::new();
    let bbox = face.outline_glyph(TtfGlyphId(glyph.get()), &mut collector)?;
    collector.close_current();
    let placement = Placement::new(bbox, scale)?;
    let edges: Vec<Edge> = collector
        .contours
        .iter()
        .flat_map(|contour| edges_of(contour, scale))
        .collect();
    (!edges.is_empty()).then_some((edges, placement))
}

/// The closed polygon `contour`, scaled, as its edges.
fn edges_of(contour: &Contour, scale: f32) -> impl Iterator<Item = Edge> + '_ {
    let scaled = move |&(x, y): &(f32, f32)| (x * scale, y * scale);
    let ends = contour.iter().skip(1).chain(contour.first());
    contour
        .iter()
        .zip(ends)
        .map(move |(start, end)| (scaled(start), scaled(end)))
}

/// The same [`Placement`] [`rasterize_glyph`] fills, from the outline's bounding
/// box alone.
fn glyph_placement(face: &Face<'_>, glyph: GlyphId, size: Au) -> Option<Placement> {
    let scale = units_per_em_scale(face, size)?;
    let bbox = face.glyph_bounding_box(TtfGlyphId(glyph.get()))?;
    Placement::new(bbox, scale)
}

/// Where a glyph's mask sits relative to the pen, and how many pixels it covers.
#[derive(Clone, Copy)]
struct Placement {
    origin_x: f32,
    origin_y: f32,
    width: u32,
    height: u32,
}

impl Placement {
    /// `None` when the scaled box covers no whole pixel.
    fn new(bbox: ttf_parser::Rect, scale: f32) -> Option<Self> {
        let width_px = ((f32::from(bbox.x_max) - f32::from(bbox.x_min)) * scale).ceil();
        let height_px = ((f32::from(bbox.y_max) - f32::from(bbox.y_min)) * scale).ceil();
        let width = finite_extent(width_px);
        let height = finite_extent(height_px);
        if width == 0 || height == 0 {
            return None;
        }
        Some(Self {
            origin_x: f32::from(bbox.x_min) * scale,
            origin_y: f32::from(bbox.y_max) * scale,
            width,
            height,
        })
    }

    /// The offset from the pen to the mask's top-left corner.
    fn bearing(self) -> Point {
        Point::new(
            Au::from_px(crate::domain::unit::Px::new(self.origin_x)).unwrap_or(Au::ZERO),
            Au::from_px(crate::domain::unit::Px::new(-self.origin_y)).unwrap_or(Au::ZERO),
        )
    }

    fn bounds(self) -> Option<Rect> {
        let width = Au::from_surface_length(self.width)?;
        let height = Au::from_surface_length(self.height)?;
        Some(Rect::new(self.bearing(), Size::new(width, height)?))
    }
}

/// A closed polygon in font-design units, flattened from the outline's
/// (possibly curved) segments.
type Contour = Vec<(f32, f32)>;

/// One straight side of a flattened contour, in pixels.
type Edge = ((f32, f32), (f32, f32));

/// Collects an outline's contours, flattening quadratic and cubic curves into
/// straight segments as they arrive.
struct OutlineCollector {
    contours: Vec<Contour>,
    current: Contour,
    cursor: (f32, f32),
}

impl OutlineCollector {
    const fn new() -> Self {
        Self {
            contours: Vec::new(),
            current: Vec::new(),
            cursor: (0.0, 0.0),
        }
    }

    fn close_current(&mut self) {
        if self.current.len() >= 2 {
            self.contours.push(std::mem::take(&mut self.current));
        }
        self.current.clear();
    }
}

impl OutlineBuilder for OutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close_current();
        self.current.push((x, y));
        self.cursor = (x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.current.push((x, y));
        self.cursor = (x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let start = self.cursor;
        for step in 1..=CURVE_STEPS {
            let t = f32::from(step) / f32::from(CURVE_STEPS);
            self.current.push(quad_point(start, (x1, y1), (x, y), t));
        }
        self.cursor = (x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let start = self.cursor;
        for step in 1..=CURVE_STEPS {
            let t = f32::from(step) / f32::from(CURVE_STEPS);
            self.current
                .push(cubic_point(start, (x1, y1), (x2, y2), (x, y), t));
        }
        self.cursor = (x, y);
    }

    fn close(&mut self) {
        self.close_current();
    }
}

/// Evaluates a quadratic Bézier at `t`. `mul_add` would shave a rounding step
/// per term, but turns a textbook formula into an unreadable one for no
/// coverage-relevant precision gain — a rasterizer's AA coverage does not need
/// the last bit of `f32` accuracy.
#[allow(clippy::suboptimal_flops)]
fn quad_point(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let x = u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0;
    let y = u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1;
    (x, y)
}

/// Evaluates a cubic Bézier at `t`. See [`quad_point`] for why `mul_add` is
/// waived here too.
#[allow(clippy::suboptimal_flops)]
fn cubic_point(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let x = u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0;
    let y = u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1;
    (x, y)
}

/// Rasterizes the cells of `window` in the mask `placement` describes, using
/// `GLYPH_SAMPLES²` supersampling and the standard signed-crossing
/// winding-number test (Sunday's algorithm) — the non-zero fill rule every
/// outline font format assumes. A cell's samples depend only on its place in
/// the whole mask.
fn fill_outline(edges: &[Edge], placement: Placement, window: CellWindow) -> GlyphBitmap {
    let mut coverage = Vec::with_capacity(area(window.columns, window.rows));
    for row in (window.first_row..).take(usize::try_from(window.rows).unwrap_or(0)) {
        let top = placement.origin_y - pixels_to_f32(row);
        let scanlines = scanlines(edges, top);
        let columns = (window.first_column..).take(usize::try_from(window.columns).unwrap_or(0));
        coverage.extend(columns.map(|column| {
            let left = placement.origin_x + pixels_to_f32(column);
            sample_pixel(&scanlines, left)
        }));
    }
    let bearing = window.bearing(placement.bearing());
    GlyphBitmap::new(window.columns, window.rows, coverage, bearing)
        .unwrap_or_else(GlyphBitmap::empty)
}

/// One row of samples: its height, and the edges that cross it. Only those
/// change a winding number there, so a large glyph is not asked about every
/// edge at every sample.
struct Scanline {
    height: f32,
    crossing: Vec<Edge>,
}

/// The sample rows of the pixel row whose top is `top`.
fn scanlines(edges: &[Edge], top: f32) -> Vec<Scanline> {
    (0..GLYPH_SAMPLES)
        .map(|row| {
            let height = top - sample_offset(row);
            let crossing = edges
                .iter()
                .copied()
                .filter(|&(start, end)| (start.1 <= height) != (end.1 <= height))
                .collect();
            Scanline { height, crossing }
        })
        .collect()
}

/// How far into its pixel sample `index` sits, on either axis.
fn sample_offset(index: u8) -> f32 {
    let cell = 1.0 / f32::from(GLYPH_SAMPLES);
    (f32::from(index) + 0.5) * cell
}

fn finite_extent(value: f32) -> u32 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    f32_to_pixels(value)
}

fn area(width: u32, height: u32) -> usize {
    usize::try_from(width)
        .ok()
        .zip(usize::try_from(height).ok())
        .and_then(|(width, height)| width.checked_mul(height))
        .unwrap_or(0)
}

/// The coverage of the pixel starting at `left` on the rows of `scanlines`, in
/// `0..=255`.
fn sample_pixel(scanlines: &[Scanline], left: f32) -> u8 {
    let inside = scanlines
        .iter()
        .flat_map(|scanline| (0..GLYPH_SAMPLES).map(move |column| (scanline, column)))
        .filter(|&(scanline, column)| {
            let point = (left + sample_offset(column), scanline.height);
            winding_number(&scanline.crossing, point) != 0
        })
        .fold(0_u32, |count, _| count.saturating_add(1));
    let total = u32::from(GLYPH_SAMPLES).saturating_mul(u32::from(GLYPH_SAMPLES));
    scale_to_byte(inside, total)
}

/// Dan Sunday's winding-number test over edges that all cross `point`'s row:
/// nonzero means inside, under the nonzero fill rule.
fn winding_number(crossing: &[Edge], point: (f32, f32)) -> i32 {
    crossing.iter().fold(0_i32, |winding, &(start, end)| {
        if start.1 <= point.1 {
            return winding.saturating_add(i32::from(is_left(start, end, point) > 0.0));
        }
        winding.saturating_sub(i32::from(is_left(start, end, point) < 0.0))
    })
}

/// Signed area of the triangle `(a, b, point)` — positive when `point` is left
/// of the directed edge `a -> b`. See [`quad_point`] for why `mul_add` is
/// waived.
#[allow(clippy::suboptimal_flops)]
fn is_left(a: (f32, f32), b: (f32, f32), point: (f32, f32)) -> f32 {
    (b.0 - a.0) * (point.1 - a.1) - (point.0 - a.0) * (b.1 - a.1)
}

fn scale_to_byte(value: u32, total: u32) -> u8 {
    if total == 0 {
        return 0;
    }
    let scaled = value
        .saturating_mul(u32::from(u8::MAX))
        .checked_div(total)
        .unwrap_or(0);
    u8::try_from(scaled).unwrap_or(u8::MAX)
}
