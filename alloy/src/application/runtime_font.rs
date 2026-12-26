//! The font provider the running browser uses.

use graphics::{
    Au, FaceMetrics, FontId, FontProvider, FontRequest, FontSize, GlyphBitmap, GlyphId,
    GraphicsError, Rect, SyntheticFontProvider, SystemFontProvider,
};

/// The installed fonts when the host has a usable one, the deterministic
/// synthetic font otherwise.
///
/// A closed enum instead of a `dyn FontProvider`: the fallback choice is made
/// once at startup, and everything downstream stays statically dispatched.
pub enum RuntimeFontProvider {
    /// The faces of the host's font directories.
    System(Box<SystemFontProvider>),
    /// The deterministic block-glyph fallback.
    Synthetic(SyntheticFontProvider),
}

impl RuntimeFontProvider {
    /// Indexes the installed fonts, falling back to
    /// [`SyntheticFontProvider`] (with one warning) when there is none to use.
    #[must_use]
    pub fn resolve() -> Self {
        let system = SystemFontProvider::new();
        match system.face(&FontRequest::default()) {
            Ok(_) => Self::System(Box::new(system)),
            Err(error) => {
                tracing::warn!(
                    %error,
                    "no usable installed font; falling back to the synthetic font provider"
                );
                Self::Synthetic(SyntheticFontProvider::new())
            }
        }
    }
}

impl FontProvider for RuntimeFontProvider {
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError> {
        match self {
            Self::System(provider) => provider.face(request),
            Self::Synthetic(provider) => provider.face(request),
        }
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        match self {
            Self::System(provider) => provider.face_for_char(request, character),
            Self::Synthetic(provider) => provider.face_for_char(request, character),
        }
    }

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
        let font = provider.face(&FontRequest::default()).unwrap();
        let glyphs: Vec<GlyphId> = "Ag.j| "
            .chars()
            .map(|character| provider.glyph_for_char(font, character).unwrap())
            .collect();
        let size = FontSize::new(Au::from_raw(16 * graphics::AU_PER_PX));
        run_glyph_bounds_check(provider, font, size, &glyphs);
    }

    #[test]
    fn the_synthetic_fallback_never_hides_ink() {
        check(&RuntimeFontProvider::Synthetic(SyntheticFontProvider::new()));
    }

    /// Where no font is installed this checks the fallback a second time.
    #[test]
    fn the_resolved_face_never_hides_ink() {
        check(&RuntimeFontProvider::resolve());
    }
}
