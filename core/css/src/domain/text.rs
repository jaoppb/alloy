//! The value objects of [`crate::TextMeasurer`]: a run of text to measure, the
//! computed text style it is measured under, and the shaped text that comes
//! back (ADR-0031).
//!
//! `TextMeasurer` is consumed by the layout engine's inline formatting context
//! from B4; B0 defines the vocabulary and a monospace reference implementation
//! so the port is born whole.

use core::ops::Range;

use graphics::{Au, FaceMetrics, FontId, FontSize, GlyphId};

use crate::domain::computed::font::FontFamilyList;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::computed::text_advance::font_style::FontStyle;
use crate::domain::computed::text_advance::font_weight::FontWeight;

/// A run of text handed to a measurer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextRun {
    text: String,
}

impl TextRun {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The number of Unicode scalar values — the unit a fixed-advance measurer
    /// counts.
    #[must_use]
    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// The subset of computed style a measurer needs to choose a face.
///
/// It carries no spacing: advances come back natural and layout adds
/// `letter-spacing` and `word-spacing` itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ComputedText {
    size: Au,
    family: FontFamilyList,
    weight: FontWeight,
    style: FontStyle,
}

impl ComputedText {
    /// Upright, normal-weight text of no particular family, `font_size` tall.
    #[must_use]
    pub const fn new(font_size: Au) -> Self {
        Self {
            size: font_size,
            family: FontFamilyList::empty(),
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        }
    }

    /// What a measurer and a painter need of `style` to choose its face, at
    /// the computed `font_size` — so both choose the same one.
    #[must_use]
    pub fn of(style: &ComputedStyle, font_size: Au) -> Self {
        let advance = style.text_advance();
        Self::new(font_size)
            .with_font_family(style.font_family().clone())
            .with_font_weight(advance.font_weight())
            .with_font_style(advance.font_style())
    }

    #[must_use]
    pub fn with_font_family(self, font_family: FontFamilyList) -> Self {
        Self {
            family: font_family,
            ..self
        }
    }

    #[must_use]
    pub fn with_font_weight(self, font_weight: FontWeight) -> Self {
        Self {
            weight: font_weight,
            ..self
        }
    }

    #[must_use]
    pub fn with_font_style(self, font_style: FontStyle) -> Self {
        Self {
            style: font_style,
            ..self
        }
    }

    #[must_use]
    pub const fn font_size(&self) -> Au {
        self.size
    }

    #[must_use]
    pub const fn font_family(&self) -> &FontFamilyList {
        &self.family
    }

    #[must_use]
    pub const fn font_weight(&self) -> FontWeight {
        self.weight
    }

    #[must_use]
    pub const fn font_style(&self) -> FontStyle {
        self.style
    }
}

/// One glyph of a measured run: which one, how far the pen moves after it at
/// its natural width, and the bytes of the [`TextRun`] it stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShapedGlyph {
    glyph: GlyphId,
    advance: Au,
    source: Range<usize>,
}

impl ShapedGlyph {
    #[must_use]
    pub const fn new(glyph: GlyphId, advance: Au, source: Range<usize>) -> Self {
        Self {
            glyph,
            advance,
            source,
        }
    }

    #[must_use]
    pub const fn glyph(&self) -> GlyphId {
        self.glyph
    }

    #[must_use]
    pub const fn advance(&self) -> Au {
        self.advance
    }

    #[must_use]
    pub fn source(&self) -> Range<usize> {
        self.source.clone()
    }
}

/// Consecutive glyphs of one face at one size, with that face's vertical
/// metrics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapedRun {
    font: FontId,
    size: FontSize,
    metrics: FaceMetrics,
    glyphs: Vec<ShapedGlyph>,
}

impl ShapedRun {
    #[must_use]
    pub fn new(
        font: FontId,
        size: FontSize,
        metrics: FaceMetrics,
        glyphs: impl IntoIterator<Item = ShapedGlyph>,
    ) -> Self {
        Self {
            font,
            size,
            metrics,
            glyphs: glyphs.into_iter().collect(),
        }
    }

    #[must_use]
    pub const fn font(&self) -> FontId {
        self.font
    }

    /// The size the run was measured at, which it is painted at.
    #[must_use]
    pub const fn size(&self) -> FontSize {
        self.size
    }

    #[must_use]
    pub const fn metrics(&self) -> FaceMetrics {
        self.metrics
    }

    pub fn glyphs(&self) -> impl Iterator<Item = &ShapedGlyph> + '_ {
        self.glyphs.iter()
    }
}

/// What a measurer answers: the runs of a [`TextRun`], in text order.
///
/// There is always at least the first run, and the text knows the face a line
/// box takes its height from: empty text answers one run with no glyphs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapedText {
    metrics: FaceMetrics,
    first: ShapedRun,
    rest: Vec<ShapedRun>,
}

impl ShapedText {
    #[must_use]
    pub const fn new(first: ShapedRun) -> Self {
        Self {
            metrics: first.metrics(),
            first,
            rest: Vec::new(),
        }
    }

    /// This text followed by `run`, set in another face.
    #[must_use]
    pub fn followed_by(mut self, run: ShapedRun) -> Self {
        self.rest.push(run);
        self
    }

    pub fn runs(&self) -> impl Iterator<Item = &ShapedRun> + '_ {
        core::iter::once(&self.first).chain(&self.rest)
    }

    /// This text set on lines sized by `metrics`: those of the primary face,
    /// when the first run had to be set in another. A fallback face never
    /// makes a line taller.
    #[must_use]
    pub fn with_primary_metrics(self, metrics: FaceMetrics) -> Self {
        Self { metrics, ..self }
    }

    /// The metrics of the primary face — the first run's, unless said
    /// otherwise.
    #[must_use]
    pub const fn metrics(&self) -> FaceMetrics {
        self.metrics
    }

    /// The natural width of every glyph, saturating.
    #[must_use]
    pub fn width(&self) -> Au {
        self.runs()
            .flat_map(ShapedRun::glyphs)
            .fold(Au::ZERO, |width, glyph| {
                width.saturating_add(glyph.advance())
            })
    }
}
