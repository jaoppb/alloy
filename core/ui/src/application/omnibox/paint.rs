//! Declarative rendering of the browser search and address bar (omnibox).
//!
//! Emits declarative [`DisplayCommand`] instructions into a [`DisplayListBuilder`],
//! adhering to the Skeleton and Muscle architecture (ADR-0003) and Object Calisthenics
//! (ADR-0010) without third-party GUI dependencies.

use graphics::{
    AU_PER_PX, Au, Color, DisplayListBuilder, FaceMetrics, FontId, FontProvider, FontSize, GlyphId,
    GlyphInstance, GlyphRun, GraphicsError, Point, Px, PxRect, Rect, Size,
};

use super::view::{BarLayout, BarView, chrome_face};
use crate::domain::omnibox::OmniboxState;
use crate::domain::theme::{ChromeHeight, OmniboxTheme};

/// The size the chrome text is set at: 16px.
pub(super) const CHROME_SIZE: FontSize = FontSize::new(Au::from_raw(16 * AU_PER_PX));

/// What marks a rejected address besides the colour of its ring.
const REJECTED_MARK: &str = "!";

/// Declarative painter for the browser omnibox navigation chrome.
pub struct OmniboxPainter<'a, F: FontProvider> {
    font_provider: &'a F,
    theme: OmniboxTheme,
}

impl<F: FontProvider> Clone for OmniboxPainter<'_, F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F: FontProvider> Copy for OmniboxPainter<'_, F> {}

impl<F: FontProvider> std::fmt::Debug for OmniboxPainter<'_, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OmniboxPainter")
            .field("theme", &self.theme)
            .finish_non_exhaustive()
    }
}

impl<'a, F: FontProvider> OmniboxPainter<'a, F> {
    /// Create a new omnibox painter using the specified font provider.
    #[must_use]
    pub const fn new(font_provider: &'a F) -> Self {
        Self {
            font_provider,
            theme: OmniboxTheme::DEFAULT,
        }
    }

    /// Set a custom omnibox styling theme.
    #[must_use]
    pub const fn with_theme(mut self, theme: OmniboxTheme) -> Self {
        self.theme = theme;
        self
    }

    /// Set a custom chrome height.
    #[must_use]
    pub const fn with_chrome_height(mut self, height: ChromeHeight) -> Self {
        self.theme = self.theme.with_chrome_height(height);
        self
    }

    /// Access the registered styling theme.
    #[must_use]
    pub const fn theme(&self) -> &OmniboxTheme {
        &self.theme
    }

    /// Access the registered chrome height.
    #[must_use]
    pub const fn chrome_height(&self) -> ChromeHeight {
        self.theme.chrome_height()
    }

    /// Returns the bounding rectangle of the omnibox input box in pixels.
    #[must_use]
    pub fn input_box_bounds(&self, width: Px) -> Option<PxRect> {
        let width_au = Au::from_px(width)?;
        let bounds = self.theme.input_box_bounds(width_au)?;
        Some(rect_to_px_rect(bounds))
    }

    /// Paints the omnibox chrome into the display list builder.
    ///
    /// # Errors
    ///
    /// [`GraphicsError`] when the font provider lacks the face or a glyph.
    pub fn paint(
        &self,
        state: &OmniboxState,
        width: Px,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let Some(width_au) = Au::from_px(width) else {
            return Ok(());
        };
        if width_au.is_zero() || width_au.is_negative() {
            return Ok(());
        }
        self.paint_valid(state, width_au, builder)
    }

    fn paint_valid(
        &self,
        state: &OmniboxState,
        width: Au,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        self.paint_background(width, builder)?;
        let Some(bounds) = self.theme.input_box_bounds(width) else {
            return Ok(());
        };
        paint_input_chrome(state, bounds, &self.theme, builder)?;
        self.paint_content(state, bounds, builder)
    }

    fn paint_background(
        &self,
        width: Au,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let chrome_height_au = self.chrome_height().to_au();
        let Some(size) = Size::new(width, chrome_height_au) else {
            return Ok(());
        };
        let chrome_rect = Rect::new(Point::ORIGIN, size);
        builder.draw_rect(
            rect_to_px_rect(chrome_rect),
            self.theme.chrome_background_color(),
        )
    }

    fn paint_content(
        &self,
        state: &OmniboxState,
        bounds: Rect,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let metrics = self
            .font_provider
            .metrics(chrome_face(self.font_provider)?, CHROME_SIZE)?;
        let baseline_y = calculate_baseline_y(bounds, metrics);
        let layout = BarLayout::new(&self.theme, self.width_of(bounds), self.font_provider);
        if let Some(view) = BarView::new(state, &layout)? {
            self.paint_line(state, &view, baseline_y, metrics, builder)?;
        }
        self.paint_rejected_mark(state, bounds, baseline_y, builder)
    }

    /// The chrome's width, from the box it centres.
    const fn width_of(&self, bounds: Rect) -> Au {
        let margin = self.theme.input_box_margin_x();
        bounds
            .size()
            .width()
            .saturating_add(margin)
            .saturating_add(margin)
    }

    /// The selection, the text and the caret, clipped to the text's area.
    fn paint_line(
        &self,
        state: &OmniboxState,
        view: &BarView,
        baseline_y: Au,
        metrics: FaceMetrics,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let nothing = state.text().is_empty() && !state.is_focused();
        if nothing || view.area().size().width() == Au::ZERO {
            return Ok(());
        }
        builder.push_clip(rect_to_px_rect(view.area()))?;
        self.paint_selection(state, view, baseline_y, metrics, builder)?;
        self.paint_text(view, baseline_y, builder)?;
        self.paint_caret_if_focused(state, view, baseline_y, metrics, builder)?;
        builder.pop_clip()
    }

    fn paint_selection(
        &self,
        state: &OmniboxState,
        view: &BarView,
        baseline_y: Au,
        metrics: FaceMetrics,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let selected = state.selection().filter(|range| !range.is_empty());
        let Some(selected) = selected.filter(|_| state.is_focused()) else {
            return Ok(());
        };
        let left = view.screen_x(selected.start);
        let width = view.screen_x(selected.end).saturating_sub(left);
        fill_line(
            left,
            width,
            baseline_y,
            metrics,
            self.theme.selection_color(),
            builder,
        )
    }

    /// The cue of a rejected address that does not rely on colour (WCAG 1.4.1):
    /// a `!` at the right end of the box, on a patch that hides any text there.
    fn paint_rejected_mark(
        &self,
        state: &OmniboxState,
        bounds: Rect,
        baseline_y: Au,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        if !state.is_invalid() {
            return Ok(());
        }
        let Some(patch) = rejected_patch(bounds, &self.theme, self.font_provider)? else {
            return Ok(());
        };
        // Rounded like the inside of the box, so it leaves the ring's corners.
        builder.draw_rounded_rect(
            rect_to_px_rect(patch),
            self.theme.input_background_color(),
            self.theme.focus_inner_radius(),
        )?;
        let pen_x = patch.min_x().saturating_add(self.theme.text_padding_x());
        let run = self.build_glyph_run(REJECTED_MARK, pen_x, baseline_y)?;
        if run.is_empty() {
            return Ok(());
        }
        builder.draw_text(
            run,
            self.theme.invalid_border_color(),
            chrome_face(self.font_provider)?,
            CHROME_SIZE,
        )
    }

    fn paint_text(
        &self,
        view: &BarView,
        baseline_y: Au,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let mut run = GlyphRun::new();
        for (glyph, x) in view.glyphs() {
            run.push(GlyphInstance::new(glyph, Point::new(x, baseline_y)));
        }
        if run.is_empty() {
            return Ok(());
        }
        let face = chrome_face(self.font_provider)?;
        builder.draw_text(run, self.theme.text_color(), face, CHROME_SIZE)
    }

    fn build_glyph_run(
        &self,
        text: &str,
        start_x: Au,
        baseline_y: Au,
    ) -> Result<GlyphRun, GraphicsError> {
        let mut run = GlyphRun::new();
        let mut pen_x = start_x;
        for character in text.chars() {
            pen_x = self.append_glyph(&mut run, character, pen_x, baseline_y)?;
        }
        Ok(run)
    }

    fn append_glyph(
        &self,
        run: &mut GlyphRun,
        character: char,
        pen_x: Au,
        baseline_y: Au,
    ) -> Result<Au, GraphicsError> {
        let font = chrome_face(self.font_provider)?;
        let glyph = self.font_provider.glyph_for_char(font, character)?;
        if glyph != GlyphId::NOTDEF {
            run.push(GlyphInstance::new(glyph, Point::new(pen_x, baseline_y)));
        }
        let advance = self.font_provider.advance(font, glyph, CHROME_SIZE)?;
        Ok(pen_x.saturating_add(advance))
    }

    fn paint_caret_if_focused(
        &self,
        state: &OmniboxState,
        view: &BarView,
        baseline_y: Au,
        metrics: FaceMetrics,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        if !state.is_focused() {
            return Ok(());
        }
        fill_line(
            view.screen_x(state.cursor_position().byte_offset()),
            self.theme.caret_width(),
            baseline_y,
            metrics,
            self.theme.caret_color(),
            builder,
        )
    }
}

/// A rectangle the height of the text, from `left`.
fn fill_line(
    left: Au,
    width: Au,
    baseline_y: Au,
    metrics: FaceMetrics,
    color: Color,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let top = baseline_y.saturating_sub(metrics.ascent());
    let height = metrics.ascent().saturating_add(metrics.descent());
    let Some(size) = Size::new(width, height) else {
        return Ok(());
    };
    let rect = Rect::new(Point::new(left, top), size);
    builder.draw_rect(rect_to_px_rect(rect), color)
}

/// The part of the box, inside its ring, that the rejected mark takes; `None`
/// when the box is too narrow for it.
pub(super) fn rejected_patch<F: FontProvider>(
    bounds: Rect,
    theme: &OmniboxTheme,
    font: &F,
) -> Result<Option<Rect>, GraphicsError> {
    let Some(inner) = inset_rect(bounds, theme.focus_border_width()) else {
        return Ok(None);
    };
    let advance = accumulate_text_advance(REJECTED_MARK, chrome_face(font)?, font)?;
    let padding = theme.text_padding_x();
    let width = advance.saturating_add(padding).saturating_add(padding);
    if width > inner.size().width() {
        return Ok(None);
    }
    let origin = Point::new(inner.max_x().saturating_sub(width), inner.min_y());
    Ok(Size::new(width, inner.size().height()).map(|size| Rect::new(origin, size)))
}

fn paint_input_chrome(
    state: &OmniboxState,
    bounds: Rect,
    theme: &OmniboxTheme,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    if state.is_focused() {
        return paint_focused_borders(bounds, ring_color(state, theme), theme, builder);
    }
    paint_unfocused_border(bounds, theme, builder)
}

const fn ring_color(state: &OmniboxState, theme: &OmniboxTheme) -> Color {
    if state.is_invalid() {
        return theme.invalid_border_color();
    }
    theme.focus_border_color()
}

fn paint_focused_borders(
    bounds: Rect,
    ring: Color,
    theme: &OmniboxTheme,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    builder.draw_rounded_rect(rect_to_px_rect(bounds), ring, theme.input_box_radius())?;
    let Some(inner_bounds) = inset_rect(bounds, theme.focus_border_width()) else {
        return Ok(());
    };
    builder.draw_rounded_rect(
        rect_to_px_rect(inner_bounds),
        theme.input_background_color(),
        theme.focus_inner_radius(),
    )
}

fn paint_unfocused_border(
    bounds: Rect,
    theme: &OmniboxTheme,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    builder.draw_rounded_rect(
        rect_to_px_rect(bounds),
        theme.input_background_color(),
        theme.input_box_radius(),
    )
}

/// Paints the browser omnibox chrome bar into a [`DisplayListBuilder`].
///
/// # Errors
///
/// [`GraphicsError`] when the font provider lacks the face or a glyph.
pub fn paint_omnibox<F: FontProvider>(
    state: &OmniboxState,
    width: Px,
    font_provider: &F,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    OmniboxPainter::new(font_provider).paint(state, width, builder)
}

/// Paints the browser omnibox chrome bar using a custom [`OmniboxTheme`].
///
/// # Errors
///
/// [`GraphicsError`] when the font provider lacks the face or a glyph.
pub fn paint_omnibox_with_theme<F: FontProvider>(
    state: &OmniboxState,
    width: Px,
    font_provider: &F,
    theme: OmniboxTheme,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    OmniboxPainter::new(font_provider)
        .with_theme(theme)
        .paint(state, width, builder)
}

/// Computes the horizontal advance in [`Au`] from the start of the text to the cursor.
///
/// # Errors
///
/// [`GraphicsError`] when the font provider lacks the face or a glyph.
pub fn compute_cursor_offset<F: FontProvider>(
    state: &OmniboxState,
    font: FontId,
    font_provider: &F,
) -> Result<Au, GraphicsError> {
    let text_before = state.buffer().text_before_cursor();
    accumulate_text_advance(text_before, font, font_provider)
}

fn accumulate_text_advance<F: FontProvider>(
    text: &str,
    font: FontId,
    font_provider: &F,
) -> Result<Au, GraphicsError> {
    let mut total_advance = Au::ZERO;
    for character in text.chars() {
        let advance = advance_for_char(font_provider, font, character)?;
        total_advance = total_advance.saturating_add(advance);
    }
    Ok(total_advance)
}

fn advance_for_char<F: FontProvider>(
    font_provider: &F,
    font: FontId,
    character: char,
) -> Result<Au, GraphicsError> {
    let glyph = font_provider.glyph_for_char(font, character)?;
    font_provider.advance(font, glyph, CHROME_SIZE)
}

const fn inset_rect(rect: Rect, inset: Au) -> Option<Rect> {
    let double_inset = inset.saturating_add(inset);
    let new_width = rect.size().width().saturating_sub(double_inset);
    let new_height = rect.size().height().saturating_sub(double_inset);
    let Some(size) = Size::new(new_width, new_height) else {
        return None;
    };
    let origin = Point::new(
        rect.min_x().saturating_add(inset),
        rect.min_y().saturating_add(inset),
    );
    Some(Rect::new(origin, size))
}

fn calculate_baseline_y(bounds: Rect, metrics: FaceMetrics) -> Au {
    let text_height = metrics.ascent().saturating_add(metrics.descent());
    let vertical_space = bounds.size().height().saturating_sub(text_height);
    let half_vertical_space = vertical_space.raw().checked_div(2).unwrap_or(0);
    let vertical_margin = Au::from_raw(half_vertical_space);
    bounds
        .min_y()
        .saturating_add(vertical_margin)
        .saturating_add(metrics.ascent())
}

fn rect_to_px_rect(rect: Rect) -> PxRect {
    PxRect::new(
        rect.min_x().to_px(),
        rect.min_y().to_px(),
        rect.size().width().to_px(),
        rect.size().height().to_px(),
    )
}
