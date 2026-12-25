//! `border-top` / `-right` / `-bottom` / `-left` (CSS Backgrounds & Borders
//! L3 §3.4): the `border` shorthand's grammar, applied to one side's width,
//! style and colour.

use crate::domain::computed::edges::LengthEdges;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::computed::visual::{
    BorderColor, BorderColorEdges, BorderStyle, BorderStyleEdges,
};
use crate::domain::length::Length;
use crate::infrastructure::cascade::visual_values;
use crate::infrastructure::parser::token::Token;

#[derive(Clone, Copy)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    fn from_shorthand(property: &str) -> Option<Self> {
        match property {
            "border-top" => Some(Self::Top),
            "border-right" => Some(Self::Right),
            "border-bottom" => Some(Self::Bottom),
            "border-left" => Some(Self::Left),
            _ => None,
        }
    }
}

/// The three computed values one side shorthand sets.
#[derive(Clone, Copy)]
struct SideBorder {
    width: Length,
    style: BorderStyle,
    color: BorderColor,
}

impl SideBorder {
    const fn read(source: &ComputedStyle, side: Side) -> Self {
        let visual = source.visual();
        let (widths, styles, colors) = (
            source.border(),
            visual.border_styles(),
            visual.border_colors(),
        );
        let (width, style, color) = match side {
            Side::Top => (widths.top(), styles.top(), colors.top()),
            Side::Right => (widths.right(), styles.right(), colors.right()),
            Side::Bottom => (widths.bottom(), styles.bottom(), colors.bottom()),
            Side::Left => (widths.left(), styles.left(), colors.left()),
        };
        Self {
            width,
            style,
            color,
        }
    }

    fn write(self, target: &ComputedStyle, side: Side) -> ComputedStyle {
        let visual = target.visual();
        let visual = visual
            .with_border_styles(self.styles(visual.border_styles(), side))
            .with_border_colors(self.colors(visual.border_colors(), side));
        target
            .clone()
            .with_border(self.widths(target.border(), side))
            .with_visual(visual)
    }

    const fn widths(self, edges: LengthEdges, side: Side) -> LengthEdges {
        match side {
            Side::Top => edges.with_top(self.width),
            Side::Right => edges.with_right(self.width),
            Side::Bottom => edges.with_bottom(self.width),
            Side::Left => edges.with_left(self.width),
        }
    }

    const fn styles(self, edges: BorderStyleEdges, side: Side) -> BorderStyleEdges {
        match side {
            Side::Top => edges.with_top(self.style),
            Side::Right => edges.with_right(self.style),
            Side::Bottom => edges.with_bottom(self.style),
            Side::Left => edges.with_left(self.style),
        }
    }

    const fn colors(self, edges: BorderColorEdges, side: Side) -> BorderColorEdges {
        match side {
            Side::Top => edges.with_top(self.color),
            Side::Right => edges.with_right(self.color),
            Side::Bottom => edges.with_bottom(self.color),
            Side::Left => edges.with_left(self.color),
        }
    }
}

pub fn apply(style: &ComputedStyle, property: &str, tokens: &[Token]) -> Option<ComputedStyle> {
    let side = Side::from_shorthand(property)?;
    let parsed = visual_values::parse_border_shorthand(tokens)?;
    let border = SideBorder {
        width: parsed.width,
        style: parsed.style,
        color: parsed.color,
    };
    Some(border.write(style, side))
}

/// The side copied from `source`: the parent for `inherit`, the initial style
/// for `initial`.
pub fn copy(
    style: &ComputedStyle,
    source: &ComputedStyle,
    property: &str,
) -> Option<ComputedStyle> {
    let side = Side::from_shorthand(property)?;
    Some(SideBorder::read(source, side).write(style, side))
}
