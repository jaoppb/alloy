//! Handles into the host-owned font store, positioned glyphs, and (v0.5 B3) the
//! rasterized product a [`crate::application::FontProvider`] hands back.
//!
//! A display list never carries font *bytes* or glyph *outlines* — it carries
//! identifiers the backend resolves through a `FontProvider`. That is what keeps
//! `DisplayList` cheap to clone, cheap to serialize, and free of any dependency
//! on how fonts were discovered.

use core::fmt;

use crate::domain::geometry::Point;
use crate::domain::unit::{AU_PER_PX, Au};

/// A face already resolved and registered with the host's font store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontId(u16);

impl FontId {
    #[must_use]
    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl fmt::Display for FontId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "font #{}", self.0)
    }
}

/// The size text is measured and painted at, in [`Au`]: never negative, never
/// above [`Self::MAXIMUM`].
///
/// A page chooses its `font-size`; taking this type caps measuring and painting
/// alike, so neither can disagree with the other (issue #57).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontSize(Au);

impl FontSize {
    /// Text of this size has zero metrics and draws nothing.
    pub const ZERO: Self = Self(Au::ZERO);
    /// The largest size text is set at: 10,000px.
    pub const MAXIMUM: Self = Self(Au::from_raw(10_000 * AU_PER_PX));

    /// `size` held within [`Self::ZERO`] and [`Self::MAXIMUM`].
    #[must_use]
    pub const fn new(size: Au) -> Self {
        if size.raw() <= 0 {
            return Self::ZERO;
        }
        if size.raw() >= Self::MAXIMUM.0.raw() {
            return Self::MAXIMUM;
        }
        Self(size)
    }

    #[must_use]
    pub const fn au(self) -> Au {
        self.0
    }
}

/// A glyph index within one face — *not* a character.
///
/// The distinction matters: the mapping from character to glyph is the face's
/// `cmap`, and it is neither injective nor stable across faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlyphId(u16);

impl GlyphId {
    /// The glyph every face reserves for "no mapping" — index 0, `.notdef`.
    pub const NOTDEF: Self = Self(0);

    #[must_use]
    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl fmt::Display for GlyphId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "glyph #{}", self.0)
    }
}

/// One glyph, already positioned by whoever laid the text out.
///
/// Positioning happens before the display list, not inside the backend: the
/// backend's job is to rasterize, and keeping shaping out of it is what lets the
/// software and GPU backends agree pixel for pixel (`PRD-005:62-63`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphInstance {
    glyph: GlyphId,
    position: Point,
}

impl GlyphInstance {
    #[must_use]
    pub const fn new(glyph: GlyphId, position: Point) -> Self {
        Self { glyph, position }
    }

    #[must_use]
    pub const fn glyph(self) -> GlyphId {
        self.glyph
    }

    /// The pen position of this glyph, on the text baseline.
    #[must_use]
    pub const fn position(self) -> Point {
        self.position
    }
}

impl fmt::Display for GlyphInstance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at {}", self.glyph, self.position)
    }
}

/// A first-class collection of positioned glyphs — one `DrawText` payload.
///
/// A collection type rather than a bare `Vec` (`ADR-0010` rule 3): a run is
/// built once and read many times, and giving it a name is what lets the
/// backend take `&GlyphRun` without exposing a mutable vector.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct GlyphRun {
    glyphs: Vec<GlyphInstance>,
}

impl GlyphRun {
    #[must_use]
    pub const fn new() -> Self {
        Self { glyphs: Vec::new() }
    }

    /// Collects a run from positioned glyphs.
    #[must_use]
    pub fn from_glyphs(glyphs: impl IntoIterator<Item = GlyphInstance>) -> Self {
        Self {
            glyphs: glyphs.into_iter().collect(),
        }
    }

    /// The same glyphs, each pen position moved.
    #[must_use]
    pub fn translated(&self, horizontal: Au, vertical: Au) -> Self {
        Self::from_glyphs(self.glyphs.iter().map(|instance| {
            let position = instance.position().translated(horizontal, vertical);
            GlyphInstance::new(instance.glyph(), position)
        }))
    }

    pub fn push(&mut self, glyph: GlyphInstance) {
        self.glyphs.push(glyph);
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.glyphs.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &GlyphInstance> + '_ {
        self.glyphs.iter()
    }
}

impl<'run> IntoIterator for &'run GlyphRun {
    type Item = &'run GlyphInstance;
    type IntoIter = core::slice::Iter<'run, GlyphInstance>;

    fn into_iter(self) -> Self::IntoIter {
        self.glyphs.iter()
    }
}

/// One decoration line a face asks for, at one size.
///
/// `position` is the distance from the baseline to the top edge of the line:
/// below the baseline for an underline, above it for a strike-through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineMetrics {
    position: Au,
    thickness: Au,
}

impl LineMetrics {
    #[must_use]
    pub const fn new(position: Au, thickness: Au) -> Self {
        Self {
            position,
            thickness,
        }
    }

    #[must_use]
    pub const fn position(self) -> Au {
        self.position
    }

    #[must_use]
    pub const fn thickness(self) -> Au {
        self.thickness
    }

    /// What is drawn for `asked` at `size`: a missing or zero value takes
    /// `fallback`'s, a value out of all proportion is held to the size (a font
    /// file is hostile input), and both are rounded to whole pixels, the
    /// thickness to one at least.
    fn settled(size: Au, asked: Option<Self>, fallback: Self) -> Self {
        let asked = asked.unwrap_or_default();
        let position = non_zero_or(asked.position, fallback.position);
        let thickness = non_zero_or(asked.thickness.larger(Au::ZERO), fallback.thickness);
        let reach = Au::ZERO.saturating_sub(size);
        Self {
            position: whole_pixels(position.larger(reach).smaller(size)),
            thickness: whole_pixels(thickness.smaller(size)).larger(Au::from_raw(AU_PER_PX)),
        }
    }
}

/// The underline and strike-through of a face at one size (issue #57). An
/// overline has no metrics of its own: it sits on the ascent with the
/// underline's thickness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecorationMetrics {
    underline: LineMetrics,
    strikeout: LineMetrics,
}

impl DecorationMetrics {
    /// The lines of a face at `size`, from what its tables say. Missing or
    /// zero values are a thickness of 1/16 of the size, an underline 1/10 of
    /// it below the baseline and a strike-through 3/10 above. Text of no size
    /// has no lines.
    #[must_use]
    pub fn new(
        size: FontSize,
        underline: Option<LineMetrics>,
        strikeout: Option<LineMetrics>,
    ) -> Self {
        let size = size.au();
        if size == Au::ZERO {
            return Self::default();
        }
        let thickness = fraction(size, 1, 16);
        Self {
            underline: LineMetrics::settled(
                size,
                underline,
                LineMetrics::new(fraction(size, 1, 10), thickness),
            ),
            strikeout: LineMetrics::settled(
                size,
                strikeout,
                LineMetrics::new(fraction(size, 3, 10), thickness),
            ),
        }
    }

    #[must_use]
    pub const fn underline(self) -> LineMetrics {
        self.underline
    }

    #[must_use]
    pub const fn strikeout(self) -> LineMetrics {
        self.strikeout
    }
}

fn non_zero_or(value: Au, fallback: Au) -> Au {
    if value == Au::ZERO {
        return fallback;
    }
    value
}

/// `size * numerator / denominator`, `denominator` never zero here.
fn fraction(size: Au, numerator: i32, denominator: i32) -> Au {
    let scaled = size.raw().saturating_mul(numerator);
    Au::from_raw(scaled.checked_div(denominator).unwrap_or(0))
}

/// `value` rounded to the nearest whole pixel, halves up.
fn whole_pixels(value: Au) -> Au {
    let half = AU_PER_PX.checked_div(2).unwrap_or(0);
    let pixels = value.raw().saturating_add(half).div_euclid(AU_PER_PX);
    Au::from_raw(pixels.saturating_mul(AU_PER_PX))
}

/// The vertical measurements of a face at one size — `PRD-005` B3.
///
/// `ascent` and `descent` are both non-negative magnitudes (distance above and
/// below the baseline, respectively), matching how every font format reports
/// them; a caller wanting a signed offset negates `descent` itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FaceMetrics {
    ascent: Au,
    descent: Au,
    line_gap: Au,
    decorations: DecorationMetrics,
}

impl FaceMetrics {
    #[must_use]
    pub const fn new(
        ascent: Au,
        descent: Au,
        line_gap: Au,
        decorations: DecorationMetrics,
    ) -> Self {
        Self {
            ascent,
            descent,
            line_gap,
            decorations,
        }
    }

    /// Where this face draws an underline and a strike-through.
    #[must_use]
    pub const fn decorations(self) -> DecorationMetrics {
        self.decorations
    }

    #[must_use]
    pub const fn ascent(self) -> Au {
        self.ascent
    }

    #[must_use]
    pub const fn descent(self) -> Au {
        self.descent
    }

    #[must_use]
    pub const fn line_gap(self) -> Au {
        self.line_gap
    }

    /// `ascent + descent + line_gap`, saturating at the `Au` extremes.
    #[must_use]
    pub const fn line_height(self) -> Au {
        self.ascent
            .saturating_add(self.descent)
            .saturating_add(self.line_gap)
    }
}

/// A rasterized glyph: a rectangular coverage mask plus the offset from the
/// glyph's pen position (on the text baseline) to the mask's top-left corner.
///
/// A first-class collection over the coverage bytes (`ADR-0010` rule 3) rather
/// than a bare `Vec<u8>`, so its own invariant — `coverage.len() ==
/// width * height` — cannot be broken by a caller. Every [`FontProvider`] gives
/// the backend one of these per glyph; the backend only ever blits it, never
/// walks a curve (`PRD-005:62-63` keeps shaping and rasterizing off the
/// backend's frozen contract).
///
/// [`FontProvider`]: crate::application::FontProvider
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlyphBitmap {
    width: u32,
    height: u32,
    coverage: Vec<u8>,
    bearing: Point,
}

impl GlyphBitmap {
    /// A mask with nothing to paint — a space, or a glyph this provider does
    /// not have. Rasterizing to nothing is not an error (`Result::Ok`); it is
    /// the correct answer for whitespace.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            coverage: Vec::new(),
            bearing: Point::ORIGIN,
        }
    }

    /// Builds a mask, refusing a `coverage` length that does not match
    /// `width * height` — a provider bug, not something a backend should paint
    /// around.
    #[must_use]
    pub fn new(width: u32, height: u32, coverage: Vec<u8>, bearing: Point) -> Option<Self> {
        let cell_count = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        if coverage.len() != cell_count {
            return None;
        }
        Some(Self {
            width,
            height,
            coverage,
            bearing,
        })
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// The offset from the glyph's pen position to this mask's top-left pixel.
    #[must_use]
    pub const fn bearing(&self) -> Point {
        self.bearing
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// How many coverage bytes the mask holds.
    #[must_use]
    pub const fn byte_len(&self) -> usize {
        self.coverage.len()
    }

    /// The coverage at `(column, row)`, `0` outside the mask — never a panic on
    /// an out-of-range query.
    #[must_use]
    pub fn coverage_at(&self, column: u32, row: u32) -> u8 {
        if column >= self.width || row >= self.height {
            return 0;
        }
        let Ok(width) = usize::try_from(self.width) else {
            return 0;
        };
        let Ok(row) = usize::try_from(row) else {
            return 0;
        };
        let Ok(column) = usize::try_from(column) else {
            return 0;
        };
        let Some(index) = row
            .checked_mul(width)
            .and_then(|base| base.checked_add(column))
        else {
            return 0;
        };
        self.coverage.get(index).copied().unwrap_or(0)
    }
}
