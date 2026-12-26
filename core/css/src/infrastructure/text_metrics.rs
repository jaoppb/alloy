//! [`MonospaceMetrics`] — a deterministic [`TextMeasurer`] placeholder.
//!
//! Every glyph advances a fixed `0.6 × font-size`; a face is `0.8 × font-size`
//! above its baseline and `0.4 × font-size` below it, with no line gap, so a
//! `normal` line is `1.2 × font-size` tall. All are exact integer fractions of
//! the [`Au`] font size, so the result is byte-identical on every platform.
//! The glyph ids are the ones `graphics::SyntheticFontProvider` draws.

use graphics::{Au, DecorationMetrics, FaceMetrics, FontId, FontSize, GlyphId};

use crate::application::ports::TextMeasurer;
use crate::domain::error::{CssError, CssStage};
use crate::domain::text::{ComputedText, ShapedGlyph, ShapedRun, ShapedText, TextRun};

/// Numerator / denominator of the fixed glyph advance (`0.6`).
const ADVANCE: (i32, i32) = (3, 5);
/// The fixed ascent (`0.8`).
const ASCENT: (i32, i32) = (4, 5);
/// The fixed ascent plus descent (`1.2`).
const HEIGHT: (i32, i32) = (6, 5);
/// The one glyph every character but white space maps to.
const BLOCK: GlyphId = GlyphId::new(1);
/// The face id unless another is asked for.
const DEFAULT_FACE: FontId = FontId::new(1);

/// A fixed-advance, single-face measurer.
#[derive(Clone, Copy, Debug)]
pub struct MonospaceMetrics {
    font: FontId,
}

impl MonospaceMetrics {
    #[must_use]
    pub const fn new() -> Self {
        Self { font: DEFAULT_FACE }
    }

    /// A measurer whose runs name `font`.
    #[must_use]
    pub const fn with_font(font: FontId) -> Self {
        Self { font }
    }
}

impl Default for MonospaceMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl TextMeasurer for MonospaceMetrics {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        let font_size = FontSize::new(style.font_size());
        let size = font_size.au().raw();
        let advance = scale(size, ADVANCE)?;
        let ascent = scale(size, ASCENT)?;
        // The descent is what is left of the height, so the two add up to
        // `1.2 × font-size` exactly whatever each rounding did.
        let descent = scale(size, HEIGHT)?.saturating_sub(ascent);
        let glyphs = run.as_str().char_indices().map(|(start, character)| {
            let glyph = if character.is_whitespace() {
                GlyphId::NOTDEF
            } else {
                BLOCK
            };
            let end = start.saturating_add(character.len_utf8());
            ShapedGlyph::new(glyph, advance, start..end)
        });
        let metrics = FaceMetrics::new(
            ascent,
            descent,
            Au::ZERO,
            DecorationMetrics::new(font_size, None, None),
        );
        Ok(ShapedText::new(ShapedRun::new(
            self.font, font_size, metrics, glyphs,
        )))
    }
}

fn scale(value: i32, (numerator, denominator): (i32, i32)) -> Result<Au, CssError> {
    value
        .checked_mul(numerator)
        .and_then(|product| product.checked_div(denominator))
        .map(Au::from_raw)
        .ok_or_else(|| CssError::unsupported(CssStage::Measure, "font size too large to measure"))
}
