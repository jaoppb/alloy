//! [`FontBackedMeasurer`] — a real, font-backed [`TextMeasurer`] (v0.5 B3).
//!
//! Delegates every measurement to a `graphics::FontProvider`: glyph lookup,
//! per-glyph advance, and vertical face metrics. [`MonospaceMetrics`] stays
//! the default this crate's own tests use — a real font is only as
//! deterministic as the bytes backing it, and `SyntheticFontProvider` already
//! covers "deterministic and real-provider-shaped" for anyone who wants that
//! without installed fonts.
//!
//! [`MonospaceMetrics`]: crate::infrastructure::text_metrics::MonospaceMetrics

use core::ops::Range;
use std::sync::Arc;

use graphics::{FontId, FontProvider, FontSize};

use crate::application::ports::TextMeasurer;
use crate::domain::error::{CssError, CssStage};
use crate::domain::text::{ComputedText, ShapedGlyph, ShapedRun, ShapedText, TextRun};

/// A [`TextMeasurer`] backed by a real `graphics::FontProvider`.
///
/// Holds one `font`; the size is the computed one of each run.
pub struct FontBackedMeasurer {
    provider: Arc<dyn FontProvider>,
    font: FontId,
}

impl FontBackedMeasurer {
    #[must_use]
    pub const fn new(provider: Arc<dyn FontProvider>, font: FontId) -> Self {
        Self { provider, font }
    }
}

impl TextMeasurer for FontBackedMeasurer {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        let size = FontSize::new(style.font_size());
        let metrics = self
            .provider
            .metrics(self.font, size)
            .map_err(|error| font_error(&error))?;
        let mut glyphs = Vec::new();
        for (start, character) in run.as_str().char_indices() {
            let end = start.saturating_add(character.len_utf8());
            glyphs.push(self.shape(character, start..end, size)?);
        }
        Ok(ShapedText::new(ShapedRun::new(
            self.font, size, metrics, glyphs,
        )))
    }
}

impl FontBackedMeasurer {
    fn shape(
        &self,
        character: char,
        source: Range<usize>,
        size: FontSize,
    ) -> Result<ShapedGlyph, CssError> {
        let glyph = self
            .provider
            .glyph_for_char(self.font, character)
            .map_err(|error| font_error(&error))?;
        let advance = self
            .provider
            .advance(self.font, glyph, size)
            .map_err(|error| font_error(&error))?;
        Ok(ShapedGlyph::new(glyph, advance, source))
    }
}

fn font_error(error: &graphics::GraphicsError) -> CssError {
    CssError::unsupported(CssStage::Measure, error.to_string())
}
