//! [`SyntheticFontProvider`] — the deterministic [`FontProvider`] every golden
//! and conformance test uses.
//!
//! No filesystem, no real glyph shapes: every glyph a registered font can
//! produce is the same filled block, sized as an exact integer
//! fraction of the size asked for — the same technique
//! [`crate::MonospaceMetrics`]'s `core/css` counterpart uses, so both halves of
//! a golden agree on what "deterministic" means. Bit-identical on every OS,
//! which is the entire point (`ADR-0016`).

use crate::application::FontProvider;
use crate::domain::error::GraphicsError;
use crate::domain::font::{DecorationMetrics, FaceMetrics, FontId, FontSize, GlyphBitmap, GlyphId};
use crate::domain::font_request::FontRequest;
use crate::domain::geometry::{Point, Rect, Size};
use crate::domain::unit::{AU_PER_PX, Au};
use crate::infrastructure::font::window::CellWindow;

/// Numerator / denominator of the fixed glyph block width (`0.6`) — matches
/// `core/css`'s `MonospaceMetrics` advance fraction.
const BLOCK_WIDTH_NUMERATOR: i32 = 3;
const BLOCK_WIDTH_DENOMINATOR: i32 = 5;
/// Numerator / denominator of the fixed glyph block height (`0.7`).
const BLOCK_HEIGHT_NUMERATOR: i32 = 7;
const BLOCK_HEIGHT_DENOMINATOR: i32 = 10;
/// Numerator / denominator of the fixed ascent (`0.8`).
const ASCENT_NUMERATOR: i32 = 4;
const ASCENT_DENOMINATOR: i32 = 5;
/// Numerator / denominator of the fixed descent (`0.2`).
const DESCENT_NUMERATOR: i32 = 1;
const DESCENT_DENOMINATOR: i32 = 5;

/// The one face [`SyntheticFontProvider`] has.
const FACE: FontId = FontId::new(1);

/// A deterministic, filesystem-free [`FontProvider`]: one face, at any size.
#[derive(Clone, Copy, Debug, Default)]
pub struct SyntheticFontProvider;

impl SyntheticFontProvider {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn known(font: FontId) -> Result<(), GraphicsError> {
        if font == FACE {
            return Ok(());
        }
        Err(GraphicsError::FontUnavailable { font })
    }
}

impl FontProvider for SyntheticFontProvider {
    /// Every request is answered by the one face, which has every character.
    fn face(&self, _request: &FontRequest) -> Result<FontId, GraphicsError> {
        Ok(FACE)
    }

    fn face_for_char(
        &self,
        _request: &FontRequest,
        _character: char,
    ) -> Result<FontId, GraphicsError> {
        Ok(FACE)
    }

    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        Self::known(font)?;
        let Some(block) = block(size.au(), glyph) else {
            return Ok(GlyphBitmap::empty());
        };
        let window = CellWindow::whole(block.width, block.height);
        block
            .fill(window)
            .ok_or(GraphicsError::FontUnavailable { font })
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        Self::known(font)?;
        let Some(block) = block(size.au(), glyph) else {
            return Ok(GlyphBitmap::empty());
        };
        let Some(window) = block
            .bounds()
            .and_then(|bounds| CellWindow::meeting(bounds, area))
        else {
            return Ok(GlyphBitmap::empty());
        };
        block
            .fill(window)
            .ok_or(GraphicsError::FontUnavailable { font })
    }

    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        Self::known(font)?;
        Ok(block(size.au(), glyph).and_then(Block::bounds))
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        Self::known(font)?;
        let ascent = fraction_au(size.au(), ASCENT_NUMERATOR, ASCENT_DENOMINATOR);
        let descent = fraction_au(size.au(), DESCENT_NUMERATOR, DESCENT_DENOMINATOR);
        let decorations = DecorationMetrics::new(size, None, None);
        Ok(FaceMetrics::new(ascent, descent, Au::ZERO, decorations))
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        Self::known(font)?;
        if character.is_whitespace() {
            return Ok(GlyphId::NOTDEF);
        }
        Ok(GlyphId::new(1))
    }

    /// Every glyph — including the whitespace stand-in [`GlyphId::NOTDEF`] —
    /// advances by the same fixed block width. Monospaced by construction,
    /// which is exactly what makes this provider deterministic.
    fn advance(&self, font: FontId, _glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        Self::known(font)?;
        Ok(fraction_au(
            size.au(),
            BLOCK_WIDTH_NUMERATOR,
            BLOCK_WIDTH_DENOMINATOR,
        ))
    }
}

/// Where the filled block of one glyph sits, and how many pixels it covers.
#[derive(Clone, Copy)]
struct Block {
    width: u32,
    height: u32,
    bearing: Point,
}

impl Block {
    /// The solid mask of the cells of `window`.
    fn fill(self, window: CellWindow) -> Option<GlyphBitmap> {
        let cell_count = usize::try_from(window.columns)
            .ok()?
            .checked_mul(usize::try_from(window.rows).ok()?)?;
        let coverage = vec![u8::MAX; cell_count];
        GlyphBitmap::new(
            window.columns,
            window.rows,
            coverage,
            window.bearing(self.bearing),
        )
    }

    fn bounds(self) -> Option<Rect> {
        let width = Au::from_surface_length(self.width)?;
        let height = Au::from_surface_length(self.height)?;
        Some(Rect::new(self.bearing, Size::new(width, height)?))
    }
}

/// The block `glyph` paints at `size`, or `None` when it paints nothing.
///
/// `.notdef` is the one glyph index every face reserves, and this provider
/// treats it as "nothing to draw" — the synthetic stand-in for whitespace, since
/// a bare `GlyphId` carries no character information to test against.
fn block(size: Au, glyph: GlyphId) -> Option<Block> {
    if glyph == GlyphId::NOTDEF {
        return None;
    }
    let width = fraction_px(size, BLOCK_WIDTH_NUMERATOR, BLOCK_WIDTH_DENOMINATOR);
    let height = fraction_px(size, BLOCK_HEIGHT_NUMERATOR, BLOCK_HEIGHT_DENOMINATOR);
    if width == 0 || height == 0 {
        return None;
    }
    let ascent = fraction_au(size, ASCENT_NUMERATOR, ASCENT_DENOMINATOR);
    Some(Block {
        width,
        height,
        bearing: Point::new(Au::ZERO, Au::ZERO.saturating_sub(ascent)),
    })
}

fn fraction_au(size: Au, numerator: i32, denominator: i32) -> Au {
    let scaled = size
        .raw()
        .checked_mul(numerator)
        .and_then(|value| value.checked_div(denominator))
        .unwrap_or(0);
    Au::from_raw(scaled)
}

fn fraction_px(size: Au, numerator: i32, denominator: i32) -> u32 {
    let au = fraction_au(size, numerator, denominator);
    let whole_pixels = au.raw().checked_div(AU_PER_PX).unwrap_or(0);
    u32::try_from(whole_pixels).unwrap_or(0)
}
