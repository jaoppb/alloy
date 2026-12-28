//! Where the address is on screen: the measured text, the box it is clipped to
//! and how far it is scrolled. The painter draws from it and the pointer is
//! read against it, so the two cannot disagree.

use graphics::{Au, FontId, FontProvider, GlyphId, GraphicsError, Point, Rect, Size};
use unicode_segmentation::UnicodeSegmentation as _;

use super::paint::{CHROME_SIZE, rejected_patch};
use crate::domain::omnibox::OmniboxState;
use crate::domain::theme::OmniboxTheme;

/// What the address bar is laid out with: the theme, the window's width and
/// the fonts.
#[derive(Debug)]
pub struct BarLayout<'a, F> {
    theme: &'a OmniboxTheme,
    width: Au,
    font: &'a F,
}

impl<'a, F: FontProvider> BarLayout<'a, F> {
    #[must_use]
    pub const fn new(theme: &'a OmniboxTheme, width: Au, font: &'a F) -> Self {
        Self { theme, width, font }
    }
}

/// The face the chrome text is drawn in: the host's sans-serif.
pub(super) fn chrome_face<F: FontProvider>(font: &F) -> Result<FontId, GraphicsError> {
    font.face(&graphics::FontRequest::generic(
        graphics::GenericFamily::SansSerif,
    ))
}

/// One line of chrome text: every glyph's place, and every place a caret may
/// stand, from the start of the line.
struct TextLine {
    glyphs: Vec<(GlyphId, Au)>,
    stops: Vec<(usize, Au)>,
}

impl TextLine {
    fn shape<F: FontProvider>(text: &str, font: &F) -> Result<Self, GraphicsError> {
        let face = chrome_face(font)?;
        let mut line = Self {
            glyphs: Vec::new(),
            stops: Vec::new(),
        };
        let mut pen = Au::ZERO;
        for (offset, grapheme) in text.grapheme_indices(true) {
            line.stops.push((offset, pen));
            pen = line.append(grapheme, pen, font, face)?;
        }
        line.stops.push((text.len(), pen));
        Ok(line)
    }

    fn append<F: FontProvider>(
        &mut self,
        grapheme: &str,
        start: Au,
        font: &F,
        face: FontId,
    ) -> Result<Au, GraphicsError> {
        let mut pen = start;
        for character in grapheme.chars() {
            let glyph = font.glyph_for_char(face, character)?;
            if glyph != GlyphId::NOTDEF {
                self.glyphs.push((glyph, pen));
            }
            pen = pen.saturating_add(font.advance(face, glyph, CHROME_SIZE)?);
        }
        Ok(pen)
    }

    fn x_of(&self, offset: usize) -> Au {
        let stop = self.stops.iter().find(|(stop, _)| *stop >= offset);
        stop.map_or(Au::ZERO, |&(_, x)| x)
    }

    fn width(&self) -> Au {
        self.stops.last().map_or(Au::ZERO, |&(_, x)| x)
    }

    /// The offset whose place is nearest to `x`, in raw `Au`.
    fn nearest(&self, x: f64) -> usize {
        let distance = |place: Au| (f64::from(place.raw()) - x).abs();
        let nearest = self
            .stops
            .iter()
            .min_by(|(_, left), (_, right)| distance(*left).total_cmp(&distance(*right)));
        nearest.map_or(0, |&(offset, _)| offset)
    }
}

/// The address bar's text as it stands on screen.
pub struct BarView {
    line: TextLine,
    area: Rect,
    scroll: Au,
}

impl BarView {
    /// `None` when the window has no room for the box.
    pub fn new<F: FontProvider>(
        state: &OmniboxState,
        layout: &BarLayout<'_, F>,
    ) -> Result<Option<Self>, GraphicsError> {
        let Some(bounds) = layout.theme.input_box_bounds(layout.width) else {
            return Ok(None);
        };
        let Some(area) = text_area(state, bounds, layout)? else {
            return Ok(None);
        };
        let line = TextLine::shape(&state.text(), layout.font)?;
        let mut view = Self {
            line,
            area,
            scroll: state.scroll(),
        };
        view.scroll = view.revealing(state, layout.theme.caret_width());
        Ok(Some(view))
    }

    /// The scroll that keeps the caret in the box, moving no further than
    /// that; a bar without focus shows the start.
    fn revealing(&self, state: &OmniboxState, caret_width: Au) -> Au {
        if !state.is_focused() {
            return Au::ZERO;
        }
        let width = self.area.size().width();
        let caret = self.line.x_of(state.cursor_position().byte_offset());
        let caret_end = caret.saturating_add(caret_width);
        let furthest = self.line.width().saturating_add(caret_width);
        let furthest = furthest.saturating_sub(width).max(Au::ZERO);
        let shown = self.scroll.max(caret_end.saturating_sub(width));
        shown.min(caret).min(furthest).max(Au::ZERO)
    }

    pub const fn scroll(&self) -> Au {
        self.scroll
    }

    /// The part of the box the text shows in.
    pub(super) const fn area(&self) -> Rect {
        self.area
    }

    /// Where on screen the text's `offset` is.
    pub(super) fn screen_x(&self, offset: usize) -> Au {
        self.origin().saturating_add(self.line.x_of(offset))
    }

    const fn origin(&self) -> Au {
        self.area.min_x().saturating_sub(self.scroll)
    }

    pub(super) fn glyphs(&self) -> impl Iterator<Item = (GlyphId, Au)> {
        let origin = self.origin();
        self.line
            .glyphs
            .iter()
            .map(move |&(glyph, x)| (glyph, origin.saturating_add(x)))
    }

    /// The offset under a pointer at `x`, in raw `Au` of the window.
    pub fn offset_at(&self, x: f64) -> usize {
        self.line.nearest(x - f64::from(self.origin().raw()))
    }

    /// Whether `x` is left of the text, right of it, or over it.
    pub fn side_of(&self, x: f64) -> core::cmp::Ordering {
        if x < f64::from(self.area.min_x().raw()) {
            return core::cmp::Ordering::Less;
        }
        if x > f64::from(self.area.max_x().raw()) {
            return core::cmp::Ordering::Greater;
        }
        core::cmp::Ordering::Equal
    }
}

/// The box less its padding, and less the rejected mark while there is one.
fn text_area<F: FontProvider>(
    state: &OmniboxState,
    bounds: Rect,
    layout: &BarLayout<'_, F>,
) -> Result<Option<Rect>, GraphicsError> {
    let padding = layout.theme.text_padding_x();
    let left = bounds.min_x().saturating_add(padding);
    let mut right = bounds.max_x().saturating_sub(padding);
    let patch = rejected_patch(bounds, layout.theme, layout.font)?;
    let patch = patch.filter(|_| state.is_invalid());
    if let Some(patch) = patch {
        right = right.min(patch.min_x());
    }
    let width = right.saturating_sub(left).max(Au::ZERO);
    let origin = Point::new(left, bounds.min_y());
    Ok(Size::new(width, bounds.size().height()).map(|size| Rect::new(origin, size)))
}
