//! [`FontBackedMeasurer`] — a real, font-backed [`TextMeasurer`] (v0.5 B3).
//!
//! Asks a `graphics::FontProvider` for the face of each style, for another face
//! when that one lacks a character, and for every glyph's advance and the
//! face's vertical metrics. [`MonospaceMetrics`] stays the default this crate's
//! own tests use — a real font is only as deterministic as the bytes backing
//! it, and `SyntheticFontProvider` already covers "deterministic and
//! real-provider-shaped" for anyone who wants that without installed fonts.
//!
//! [`MonospaceMetrics`]: crate::infrastructure::text_metrics::MonospaceMetrics

use core::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use graphics::{
    Au, FaceSlant, FaceWeight, FontId, FontProvider, FontRequest, FontSize, GenericFamily, GlyphId,
    RequestedFamily,
};

use crate::application::ports::TextMeasurer;
use crate::domain::computed::font::{FontFamily, GenericFamily as CssGeneric};
use crate::domain::computed::text_advance::font_style::FontStyle;
use crate::domain::error::{CssError, CssStage};
use crate::domain::text::{ComputedText, ShapedGlyph, ShapedRun, ShapedText, TextRun};

/// A [`TextMeasurer`] backed by a real `graphics::FontProvider`.
pub struct FontBackedMeasurer {
    provider: Arc<dyn FontProvider>,
    /// The last style and the request it became: neighbouring words share one.
    last: Mutex<Option<(ComputedText, FontRequest)>>,
}

impl FontBackedMeasurer {
    #[must_use]
    pub const fn new(provider: Arc<dyn FontProvider>) -> Self {
        Self {
            provider,
            last: Mutex::new(None),
        }
    }

    fn request_of(&self, style: &ComputedText) -> FontRequest {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let known = last.as_ref().filter(|(known, _)| known == style);
        if let Some((_, request)) = known {
            return request.clone();
        }
        let request = font_request(style);
        *last = Some((style.clone(), request.clone()));
        request
    }

    /// The face and glyph `character` is drawn with: the primary face's, or
    /// another's when it lacks the character.
    fn glyph_for(
        &self,
        request: &FontRequest,
        primary: FontId,
        character: char,
    ) -> Result<(FontId, GlyphId), CssError> {
        let glyph = self.glyph_in(primary, character)?;
        if glyph != GlyphId::NOTDEF || !is_searched_for(character) {
            return Ok((primary, glyph));
        }
        let face = self
            .provider
            .face_for_char(request, character)
            .map_err(|error| font_error(&error))?;
        Ok((face, self.glyph_in(face, character)?))
    }

    fn glyph_in(&self, face: FontId, character: char) -> Result<GlyphId, CssError> {
        self.provider
            .glyph_for_char(face, character)
            .map_err(|error| font_error(&error))
    }

    fn run(
        &self,
        face: FontId,
        size: FontSize,
        glyphs: Vec<ShapedGlyph>,
    ) -> Result<ShapedRun, CssError> {
        let metrics = self
            .provider
            .metrics(face, size)
            .map_err(|error| font_error(&error))?;
        Ok(ShapedRun::new(face, size, metrics, glyphs))
    }

    /// `glyph` with its advance. A default-ignorable character the face lacks
    /// takes no room: nothing is drawn for it.
    fn shape(
        &self,
        (face, glyph): (FontId, GlyphId),
        size: FontSize,
        (character, source): (char, Range<usize>),
    ) -> Result<ShapedGlyph, CssError> {
        if glyph == GlyphId::NOTDEF && is_default_ignorable(character) {
            return Ok(ShapedGlyph::new(glyph, Au::ZERO, source));
        }
        let advance = self
            .provider
            .advance(face, glyph, size)
            .map_err(|error| font_error(&error))?;
        Ok(ShapedGlyph::new(glyph, advance, source))
    }
}

impl TextMeasurer for FontBackedMeasurer {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        let request = self.request_of(style);
        let size = FontSize::new(style.font_size());
        let primary = self
            .provider
            .face(&request)
            .map_err(|error| font_error(&error))?;
        let mut stretches: Vec<(FontId, Vec<ShapedGlyph>)> = Vec::new();
        for (start, character) in run.as_str().char_indices() {
            let end = start.saturating_add(character.len_utf8());
            let (face, glyph) = self.glyph_for(&request, primary, character)?;
            let shaped = self.shape((face, glyph), size, (character, start..end))?;
            append(&mut stretches, face, shaped);
        }
        let mut stretches = stretches.into_iter();
        let (face, glyphs) = stretches.next().unwrap_or((primary, Vec::new()));
        let mut shaped = ShapedText::new(self.run(face, size, glyphs)?);
        for (face, glyphs) in stretches {
            shaped = shaped.followed_by(self.run(face, size, glyphs)?);
        }
        let metrics = self.run(primary, size, Vec::new())?.metrics();
        Ok(shaped.with_primary_metrics(metrics))
    }
}

/// `glyph` added to the last stretch when it is of `face`, else starting one.
fn append(stretches: &mut Vec<(FontId, Vec<ShapedGlyph>)>, face: FontId, glyph: ShapedGlyph) {
    if let Some((_, glyphs)) = stretches.last_mut().filter(|(last, _)| *last == face) {
        glyphs.push(glyph);
        return;
    }
    stretches.push((face, vec![glyph]));
}

/// The faces `style` asks a `graphics::FontProvider` for. A painter that needs
/// the metrics of a face, not only its glyphs, asks with the same request the
/// measurer did.
#[must_use]
pub fn font_request(style: &ComputedText) -> FontRequest {
    let families = style.font_family().iter().map(|family| match family {
        FontFamily::Named(name) => RequestedFamily::Named(Arc::clone(name.shared())),
        FontFamily::Generic(generic) => RequestedFamily::Generic(host_generic(*generic)),
    });
    let slant = match style.font_style() {
        FontStyle::Normal => FaceSlant::Normal,
        FontStyle::Italic => FaceSlant::Italic,
        FontStyle::Oblique => FaceSlant::Oblique,
    };
    FontRequest::new(families)
        .with_weight(FaceWeight::new(style.font_weight().value()))
        .with_slant(slant)
}

const fn host_generic(generic: CssGeneric) -> GenericFamily {
    match generic {
        CssGeneric::Serif => GenericFamily::Serif,
        CssGeneric::SansSerif => GenericFamily::SansSerif,
        CssGeneric::Monospace => GenericFamily::Monospace,
    }
}

/// Whether a face lacking `character` is reason to look for another: not for
/// white space, controls or characters that show nothing by themselves.
const fn is_searched_for(character: char) -> bool {
    !character.is_whitespace() && !character.is_control() && !is_default_ignorable(character)
}

/// Unicode's `Default_Ignorable_Code_Point`.
const fn is_default_ignorable(character: char) -> bool {
    matches!(
        character,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

fn font_error(error: &graphics::GraphicsError) -> CssError {
    CssError::unsupported(CssStage::Measure, error.to_string())
}
