//! [`FontProvider`] — the replaceable font-rasterization port (v0.5 B3).
//!
//! `DrawText` carries a [`FontId`] and an already-shaped, already-positioned
//! [`GlyphRun`] (`PRD-005:62-63` — shaping happens before the display list, not
//! in the backend). What the backend still needs, and does not itself know how
//! to produce, is *pixels* for each glyph: a `FontProvider` turns a `(font,
//! glyph)` pair into a [`GlyphBitmap`] the backend blits, and reports a face's
//! vertical metrics for line-height math upstream in `core/css`.
//!
//! Object-safe and speaks only this crate's own types — no `ttf-parser` type
//! crosses this seam, the same discipline [`RenderBackend`](super::RenderBackend)
//! already holds. Three adapters exist: [`TtfParserProvider`] (registered font
//! files), [`SystemFontProvider`] (the installed fonts, chosen by family,
//! weight, slant and character), and
//! [`SyntheticFontProvider`] (deterministic, no filesystem — the one every
//! golden and conformance test uses).
//!
//! [`TtfParserProvider`]: crate::infrastructure::font::TtfParserProvider
//! [`SystemFontProvider`]: crate::infrastructure::font::SystemFontProvider
//! [`SyntheticFontProvider`]: crate::infrastructure::font::SyntheticFontProvider

use crate::domain::error::GraphicsError;
use crate::domain::font::{FaceMetrics, FontId, FontSize, GlyphBitmap, GlyphId};
use crate::domain::font_request::FontRequest;
use crate::domain::geometry::Rect;
use crate::domain::unit::Au;

/// Chooses faces and resolves a [`FontId`] to rasterized glyphs, face metrics, and —
/// for `core/css`'s real `TextMeasurer` adapter (v0.5 B3) — glyph lookup and
/// advance width.
pub trait FontProvider: Send + Sync {
    /// The face `request` selects: the one text is set in, and whose metrics
    /// make its line. [`GraphicsError::FontUnavailable`] when there is no face
    /// at all.
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError>;

    /// The face to draw `character` with when [`Self::face`] lacks it: the
    /// first of the request's families that has it, then any face that does.
    /// The answer of [`Self::face`] when none has it.
    ///
    /// A [`FontId`] names the same face for as long as the provider lives.
    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError>;

    /// The coverage mask for `glyph` in `font` at `size`.
    ///
    /// An unmapped glyph (e.g. whitespace) is [`GlyphBitmap::empty`] — `Ok`,
    /// not an error. Only an unregistered `font` is
    /// [`GraphicsError::FontUnavailable`].
    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError>;

    /// The part of [`Self::rasterize`]'s mask that meets `area`, a rectangle
    /// relative to the pen: a mask of its own, sampled at the same points, so
    /// its pixels are those of the whole mask. It may reach a pixel past
    /// `area` on each side, and is [`GlyphBitmap::empty`] when they do not
    /// meet.
    ///
    /// A backend uses it for a letter too large to fill whole (#57); nothing
    /// is cached.
    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError>;

    /// The rectangle the bitmap [`Self::rasterize`] returns for `glyph` would
    /// cover, relative to the pen: its origin is the bitmap's bearing, its size
    /// the bitmap's whole-pixel dimensions. `None` when there is nothing to
    /// paint.
    ///
    /// A backend asks this first and skips glyphs that fall outside the surface
    /// or the clip (#436), so the answer must never be smaller than the bitmap,
    /// and must cost less than rasterizing it. An unregistered `font` is
    /// [`GraphicsError::FontUnavailable`].
    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError>;

    /// The vertical metrics of `font` at `size`.
    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError>;

    /// The glyph `font`'s `cmap` maps `character` to.
    ///
    /// A character with no mapping is [`GlyphId::NOTDEF`] — `Ok`, not an
    /// error, the same convention every outline font format uses. Only an
    /// unregistered `font` is [`GraphicsError::FontUnavailable`].
    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError>;

    /// How far the pen advances after painting `glyph` at `size`.
    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError>;
}
