//! What one decoration line is made of, in the five styles of
//! `text-decoration-style`, all of them rectangles. Patterns are laid from the
//! page's `x = 0`, so they continue from one fragment into the next.

use css::domain::computed::text_advance::TextDecorationStyle;
use graphics::{AU_PER_PX, Au, Color, DisplayListBuilder, GraphicsError, PxRect, Rect};

use super::DecorationKind;

/// The most rectangles one line of one fragment is made of; a fragment that
/// would need more is drawn solid.
const MOST_RECTANGLES: i32 = 4096;

/// The most rectangles the patterned lines of one page are made of, all
/// fragments together: the lines after that are drawn solid. The limit on one
/// line does not bound a page of many.
const MOST_PATTERNED_RECTANGLES_OF_A_PAGE: i32 = 1 << 18;

/// What is left of a page's rectangles for patterned lines.
#[derive(Debug)]
pub struct PatternBudget {
    left: i32,
}

impl Default for PatternBudget {
    fn default() -> Self {
        Self {
            left: MOST_PATTERNED_RECTANGLES_OF_A_PAGE,
        }
    }
}

impl PatternBudget {
    /// Spends `rectangles` on one line, or nothing when they are more than one
    /// line may have or than the page has left.
    fn spend(&mut self, rectangles: i32) -> bool {
        let is_affordable = rectangles <= self.left.min(MOST_RECTANGLES);
        if is_affordable {
            self.left = self.left.saturating_sub(rectangles);
        }
        is_affordable
    }
}

/// A wave is one period of this many thicknesses wide and two thicknesses
/// deep.
const WAVE_PERIOD: i32 = 8;

/// The horizontal extent of a fragment of text and its baseline.
#[derive(Clone, Copy, Debug)]
pub struct LineSpan {
    left: Au,
    right: Au,
    baseline: Au,
}

impl LineSpan {
    pub const fn new(content: &Rect, baseline: Au) -> Self {
        Self {
            left: content.min_x(),
            right: content.max_x(),
            baseline: whole_pixels(baseline),
        }
    }

    pub const fn baseline(self) -> Au {
        self.baseline
    }
}

/// One line: where its top is, how thick it is and how it is drawn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stroke {
    top: Au,
    thickness: Au,
    style: TextDecorationStyle,
    kind: DecorationKind,
}

impl Stroke {
    pub(super) const fn new(
        top: Au,
        thickness: Au,
        style: TextDecorationStyle,
        kind: DecorationKind,
    ) -> Self {
        Self {
            top: whole_pixels(top),
            thickness,
            style,
            kind,
        }
    }

    pub(super) fn draw(
        self,
        line: LineSpan,
        color: Color,
        budget: &mut PatternBudget,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        if self.thickness <= Au::ZERO || line.right <= line.left {
            return Ok(());
        }
        let mut brush = Brush {
            line,
            color,
            budget,
            builder,
        };
        let thickness = self.thickness.raw();
        match self.style {
            TextDecorationStyle::Double => self.draw_double(&mut brush),
            TextDecorationStyle::Dotted => self.draw_pattern(&mut brush, times(thickness, 1), 2),
            TextDecorationStyle::Dashed => self.draw_pattern(&mut brush, times(thickness, 3), 5),
            TextDecorationStyle::Wavy => self.draw_wave(&mut brush),
            // `solid`, and any style the cascade gains before paint learns it.
            _ => brush.solid(self.top, self.thickness),
        }
    }

    /// Two lines a thickness apart: the second further from the text, or one
    /// on each side of where a single line-through would be.
    fn draw_double(self, brush: &mut Brush<'_>) -> Result<(), GraphicsError> {
        let thickness = self.thickness;
        let apart = times(thickness.raw(), 2);
        let (first, second) = match self.kind {
            DecorationKind::Underline => (self.top, self.top.saturating_add(apart)),
            DecorationKind::Overline => (self.top, self.top.saturating_sub(apart)),
            DecorationKind::LineThrough => (
                self.top.saturating_sub(thickness),
                self.top.saturating_add(thickness),
            ),
        };
        brush.solid(first, thickness)?;
        brush.solid(second, thickness)
    }

    /// Pieces `length` long, one every `period` thicknesses.
    fn draw_pattern(
        self,
        brush: &mut Brush<'_>,
        length: Au,
        period: i32,
    ) -> Result<(), GraphicsError> {
        let period = times(self.thickness.raw(), period);
        let Some(starts) = brush.steps(period) else {
            return brush.solid(self.top, self.thickness);
        };
        for start in starts {
            brush.piece(start, length, self.top, self.thickness)?;
        }
        Ok(())
    }

    /// A zigzag of columns one pixel wide, going down from an underline, up
    /// from an overline and both ways about a line-through.
    fn draw_wave(self, brush: &mut Brush<'_>) -> Result<(), GraphicsError> {
        let pixel = Au::from_raw(AU_PER_PX);
        let Some(columns) = brush.steps(pixel) else {
            return brush.solid(self.top, self.thickness);
        };
        let thickness = self.thickness.raw().div_euclid(AU_PER_PX);
        let period = thickness.saturating_mul(WAVE_PERIOD).max(1);
        for column in columns {
            let phase = column.raw().div_euclid(AU_PER_PX).rem_euclid(period);
            let depth = times(phase.min(period.saturating_sub(phase)) / 2, AU_PER_PX);
            let top = match self.kind {
                DecorationKind::Underline => self.top.saturating_add(depth),
                DecorationKind::Overline => self.top.saturating_sub(depth),
                DecorationKind::LineThrough => self
                    .top
                    .saturating_sub(self.thickness)
                    .saturating_add(depth),
            };
            brush.piece(column, pixel, top, self.thickness)?;
        }
        Ok(())
    }
}

/// Draws rectangles of one colour within one fragment's extent.
struct Brush<'builder> {
    line: LineSpan,
    color: Color,
    budget: &'builder mut PatternBudget,
    builder: &'builder mut DisplayListBuilder,
}

impl Brush<'_> {
    fn solid(&mut self, top: Au, thickness: Au) -> Result<(), GraphicsError> {
        let width = self.line.right.saturating_sub(self.line.left);
        self.piece(self.line.left, width, top, thickness)
    }

    /// The part of a `length` long rectangle at `start` that is in the extent.
    fn piece(
        &mut self,
        start: Au,
        length: Au,
        top: Au,
        thickness: Au,
    ) -> Result<(), GraphicsError> {
        let left = start.larger(self.line.left);
        let right = start.saturating_add(length).smaller(self.line.right);
        if right <= left {
            return Ok(());
        }
        let rect = PxRect::new(
            left.to_px(),
            top.to_px(),
            right.saturating_sub(left).to_px(),
            thickness.to_px(),
        );
        self.builder.draw_rect(rect, self.color)
    }

    /// The starts, from the page's `x = 0`, of the periods meeting the
    /// extent, one rectangle each; `None` when the budget cannot pay for them.
    fn steps(&mut self, period: Au) -> Option<impl Iterator<Item = Au> + use<>> {
        let period = period.raw().max(1);
        let first = self.line.left.raw().div_euclid(period);
        let last = self.line.right.raw().saturating_sub(1).div_euclid(period);
        self.budget
            .spend(last.saturating_sub(first).saturating_add(1))
            .then(|| (first..=last).map(move |step| Au::from_raw(step.saturating_mul(period))))
    }
}

const fn times(value: i32, factor: i32) -> Au {
    Au::from_raw(value.saturating_mul(factor))
}

const fn whole_pixels(value: Au) -> Au {
    let half = AU_PER_PX / 2;
    let pixels = value.raw().saturating_add(half).div_euclid(AU_PER_PX);
    Au::from_raw(pixels.saturating_mul(AU_PER_PX))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

    use css::domain::computed::text_advance::TextDecorationStyle as Style;
    use graphics::{Au, Color, DisplayCommand, DisplayListBuilder, Point, Rect, Size};

    use super::{LineSpan, PatternBudget, Stroke};
    use crate::application::decoration::DecorationKind as Kind;

    /// x, y, width and height.
    type Pixels = (i32, i32, i32, i32);

    fn au(pixels: i32) -> Au {
        Au::from_whole_px(pixels).unwrap()
    }

    /// The rectangles of a 2px line at `y = 20` from `left` to `right`, each
    /// as x, y, width and height in pixels.
    fn drawn(style: Style, kind: Kind, left: i32, right: i32) -> Vec<(i32, i32, i32, i32)> {
        let size = Size::new(au(right - left), au(30)).unwrap();
        let content = Rect::new(Point::new(au(left), Au::ZERO), size);
        let mut builder = DisplayListBuilder::new();
        Stroke::new(au(20), au(2), style, kind)
            .draw(
                LineSpan::new(&content, au(16)),
                Color::rgb(0, 0, 0),
                &mut PatternBudget::default(),
                &mut builder,
            )
            .unwrap();
        let pixels = |length: Au| length.raw() / au(1).raw();
        builder
            .build()
            .unwrap()
            .iter()
            .filter_map(|command| match *command {
                DisplayCommand::DrawRect { rect, .. } => Some((
                    pixels(rect.min_x()),
                    pixels(rect.min_y()),
                    pixels(rect.size().width()),
                    pixels(rect.size().height()),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn each_style_is_made_of_its_own_rectangles() {
        let table: [(Style, Kind, &[Pixels]); 6] = [
            (Style::Solid, Kind::Underline, &[(0, 20, 12, 2)]),
            (
                Style::Double,
                Kind::Underline,
                &[(0, 20, 12, 2), (0, 24, 12, 2)],
            ),
            (
                Style::Double,
                Kind::Overline,
                &[(0, 20, 12, 2), (0, 16, 12, 2)],
            ),
            (
                Style::Double,
                Kind::LineThrough,
                &[(0, 18, 12, 2), (0, 22, 12, 2)],
            ),
            (
                Style::Dotted,
                Kind::Underline,
                &[(0, 20, 2, 2), (4, 20, 2, 2), (8, 20, 2, 2)],
            ),
            (
                Style::Dashed,
                Kind::Underline,
                &[(0, 20, 6, 2), (10, 20, 2, 2)],
            ),
        ];
        for (style, kind, expected) in table {
            assert_eq!(drawn(style, kind, 0, 12), expected, "{style} {kind:?}");
        }
    }

    #[test]
    fn a_wave_is_columns_two_thicknesses_deep_over_eight() {
        let tops = |kind| -> Vec<i32> {
            drawn(Style::Wavy, kind, 0, 17)
                .iter()
                .map(|&(_, top, width, height)| {
                    assert_eq!((width, height), (1, 2));
                    top
                })
                .collect()
        };
        let down = [
            20, 20, 21, 21, 22, 22, 23, 23, 24, 23, 23, 22, 22, 21, 21, 20, 20,
        ];

        assert_eq!(tops(Kind::Underline), down);
        assert_eq!(tops(Kind::Overline), down.map(|top| 40 - top));
        assert_eq!(tops(Kind::LineThrough), down.map(|top| top - 2));
    }

    #[test]
    fn a_pattern_continues_from_one_fragment_into_the_next() {
        for style in [Style::Dotted, Style::Dashed, Style::Wavy] {
            let whole = drawn(style, Kind::Underline, 0, 40);
            let mut parts = drawn(style, Kind::Underline, 0, 13);
            parts.extend(drawn(style, Kind::Underline, 13, 40));
            // The split may cut one piece in two; the pixels are the same.
            let pixels = |rectangles: &[(i32, i32, i32, i32)]| -> Vec<(i32, i32)> {
                rectangles
                    .iter()
                    .flat_map(|&(x, y, width, _)| (x..x + width).map(move |x| (x, y)))
                    .collect()
            };

            assert_eq!(pixels(&parts), pixels(&whole), "{style}");
        }
    }

    #[test]
    fn a_line_that_would_need_more_than_4096_rectangles_is_drawn_solid() {
        assert_eq!(drawn(Style::Wavy, Kind::Underline, 0, 4096).len(), 4096);
        assert_eq!(
            drawn(Style::Wavy, Kind::Underline, 0, 4097),
            [(0, 20, 4097, 2)]
        );
        assert_eq!(
            drawn(Style::Dotted, Kind::Underline, 0, 4 * 4096 + 1),
            [(0, 20, 4 * 4096 + 1, 2)]
        );
    }

    #[test]
    fn the_lines_of_a_page_share_its_rectangles() {
        let mut budget = PatternBudget::default();
        let full_lines = super::MOST_PATTERNED_RECTANGLES_OF_A_PAGE / super::MOST_RECTANGLES;
        for _ in 0..full_lines {
            assert!(budget.spend(super::MOST_RECTANGLES));
        }

        assert!(!budget.spend(1));
    }

    #[test]
    fn a_line_the_page_cannot_pay_for_costs_nothing() {
        let mut budget = PatternBudget { left: 10 };

        assert!(!budget.spend(11));
        assert!(budget.spend(10));
    }
}
