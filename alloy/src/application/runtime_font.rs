//! The font provider the running browser uses.

use graphics::{
    Au, FaceMetrics, FontId, FontProvider, FontSize, GenericFamily, GlyphBitmap, GlyphId,
    GraphicsError, Rect, SyntheticFontProvider, SystemFontProvider,
};

use crate::application::paint::DEFAULT_FONT;

/// A system sans-serif face when the host has one, the deterministic
/// synthetic font otherwise.
///
/// A closed enum instead of a `dyn FontProvider`: the fallback choice is made
/// once at startup, and everything downstream stays statically dispatched.
pub enum RuntimeFontProvider {
    /// A real face read from the host's font directories.
    System(SystemFontProvider),
    /// The deterministic block-glyph fallback.
    Synthetic(SyntheticFontProvider),
}

impl RuntimeFontProvider {
    /// Resolves a system sans-serif font, falling back to
    /// [`SyntheticFontProvider`] (with a warning) if none exists or parses.
    #[must_use]
    pub fn resolve() -> Self {
        match SystemFontProvider::resolve(GenericFamily::SansSerif, DEFAULT_FONT) {
            Ok(system) => Self::System(system),
            Err(error) => {
                tracing::warn!(
                    %error,
                    "could not resolve system sans-serif font; falling back to synthetic font provider"
                );
                Self::Synthetic(SyntheticFontProvider::new())
            }
        }
    }
}

impl FontProvider for RuntimeFontProvider {
    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        match self {
            Self::System(provider) => provider.rasterize(font, glyph, size),
            Self::Synthetic(provider) => provider.rasterize(font, glyph, size),
        }
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        match self {
            Self::System(provider) => provider.rasterize_within(font, glyph, size, area),
            Self::Synthetic(provider) => provider.rasterize_within(font, glyph, size, area),
        }
    }

    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        match self {
            Self::System(provider) => provider.glyph_bounds(font, glyph, size),
            Self::Synthetic(provider) => provider.glyph_bounds(font, glyph, size),
        }
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        match self {
            Self::System(provider) => provider.metrics(font, size),
            Self::Synthetic(provider) => provider.metrics(font, size),
        }
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        match self {
            Self::System(provider) => provider.glyph_for_char(font, character),
            Self::Synthetic(provider) => provider.glyph_for_char(font, character),
        }
    }

    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        match self {
            Self::System(provider) => provider.advance(font, glyph, size),
            Self::Synthetic(provider) => provider.advance(font, glyph, size),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use graphics::conformance::run_glyph_bounds_check;

    use super::*;

    fn check(provider: &RuntimeFontProvider) {
        let glyphs: Vec<GlyphId> = "Ag.j| "
            .chars()
            .map(|character| provider.glyph_for_char(DEFAULT_FONT, character).unwrap())
            .collect();
        let size = FontSize::new(Au::from_raw(16 * graphics::AU_PER_PX));
        run_glyph_bounds_check(provider, DEFAULT_FONT, size, &glyphs);
    }

    #[test]
    fn the_synthetic_fallback_never_hides_ink() {
        let synthetic = SyntheticFontProvider::new();

        check(&RuntimeFontProvider::Synthetic(synthetic));
    }

    #[test]
    fn the_system_face_never_hides_ink() {
        let Ok(system) = SystemFontProvider::resolve(GenericFamily::SansSerif, DEFAULT_FONT) else {
            return; // no system sans-serif on this machine
        };

        check(&RuntimeFontProvider::System(system));
    }
}
