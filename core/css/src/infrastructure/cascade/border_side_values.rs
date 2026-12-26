//! `border-top` / `-right` / `-bottom` / `-left` (CSS Backgrounds & Borders
//! L3 §3.4): the `border` shorthand's grammar, applied to one side's width,
//! style and colour. The `border-block` and `border-inline` shorthands write
//! the two sides their writing context maps them to the same way.

use crate::domain::computed::edges::LengthEdges;
use crate::domain::computed::logical::PhysicalSide;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::computed::visual::{
    BorderColor, BorderColorEdges, BorderStyle, BorderStyleEdges,
};
use crate::domain::length::Length;
use crate::infrastructure::cascade::visual_values::{self, ParsedBorderShorthand};
use crate::infrastructure::parser::token::Token;

fn side_of_shorthand(property: &str) -> Option<PhysicalSide> {
    match property {
        "border-top" => Some(PhysicalSide::Top),
        "border-right" => Some(PhysicalSide::Right),
        "border-bottom" => Some(PhysicalSide::Bottom),
        "border-left" => Some(PhysicalSide::Left),
        _ => None,
    }
}

/// The three computed values one side shorthand sets.
#[derive(Clone, Copy)]
pub(super) struct SideBorder {
    width: Length,
    style: BorderStyle,
    color: BorderColor,
}

impl SideBorder {
    pub(super) const fn read(source: &ComputedStyle, side: PhysicalSide) -> Self {
        let visual = source.visual();
        let (widths, styles, colors) = (
            source.border(),
            visual.border_styles(),
            visual.border_colors(),
        );
        let (width, style, color) = match side {
            PhysicalSide::Top => (widths.top(), styles.top(), colors.top()),
            PhysicalSide::Right => (widths.right(), styles.right(), colors.right()),
            PhysicalSide::Bottom => (widths.bottom(), styles.bottom(), colors.bottom()),
            PhysicalSide::Left => (widths.left(), styles.left(), colors.left()),
        };
        Self {
            width,
            style,
            color,
        }
    }

    pub(super) fn write(self, target: &ComputedStyle, side: PhysicalSide) -> ComputedStyle {
        let visual = target.visual();
        let visual = visual
            .with_border_styles(self.styles(visual.border_styles(), side))
            .with_border_colors(self.colors(visual.border_colors(), side));
        target
            .clone()
            .with_border(self.widths(target.border(), side))
            .with_visual(visual)
    }

    const fn widths(self, edges: LengthEdges, side: PhysicalSide) -> LengthEdges {
        match side {
            PhysicalSide::Top => edges.with_top(self.width),
            PhysicalSide::Right => edges.with_right(self.width),
            PhysicalSide::Bottom => edges.with_bottom(self.width),
            PhysicalSide::Left => edges.with_left(self.width),
        }
    }

    const fn styles(self, edges: BorderStyleEdges, side: PhysicalSide) -> BorderStyleEdges {
        match side {
            PhysicalSide::Top => edges.with_top(self.style),
            PhysicalSide::Right => edges.with_right(self.style),
            PhysicalSide::Bottom => edges.with_bottom(self.style),
            PhysicalSide::Left => edges.with_left(self.style),
        }
    }

    const fn colors(self, edges: BorderColorEdges, side: PhysicalSide) -> BorderColorEdges {
        match side {
            PhysicalSide::Top => edges.with_top(self.color),
            PhysicalSide::Right => edges.with_right(self.color),
            PhysicalSide::Bottom => edges.with_bottom(self.color),
            PhysicalSide::Left => edges.with_left(self.color),
        }
    }
}

impl From<ParsedBorderShorthand> for SideBorder {
    fn from(parsed: ParsedBorderShorthand) -> Self {
        Self {
            width: parsed.width,
            style: parsed.style,
            color: parsed.color,
        }
    }
}

pub fn apply(style: &ComputedStyle, property: &str, tokens: &[Token]) -> Option<ComputedStyle> {
    let side = side_of_shorthand(property)?;
    let parsed = visual_values::parse_border_shorthand(tokens)?;
    Some(SideBorder::from(parsed).write(style, side))
}

/// The side copied from `source`: the parent for `inherit`, the initial style
/// for `initial`.
pub fn copy(
    style: &ComputedStyle,
    source: &ComputedStyle,
    property: &str,
) -> Option<ComputedStyle> {
    let side = side_of_shorthand(property)?;
    Some(SideBorder::read(source, side).write(style, side))
}
