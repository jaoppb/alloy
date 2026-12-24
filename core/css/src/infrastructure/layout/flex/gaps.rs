//! The gutters of a flex container: `column-gap` and `row-gap` (CSS Box
//! Alignment L3 §8), read along the container's own axes.

use graphics::Au;

use crate::domain::computed::style::ComputedStyle;
use crate::domain::font_context::FontContext;
use crate::domain::length::Length;

/// The space between two items on a line, and between two lines.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Gaps {
    pub main: Au,
    pub cross: Au,
}

impl Gaps {
    /// The gaps of a container whose main axis is horizontal when `row`. A
    /// percentage resolves against the content box's size on the gap's own
    /// axis, and is zero when that is indefinite.
    pub fn of(
        style: &ComputedStyle,
        fonts: FontContext,
        row: bool,
        width: Option<Au>,
        height: Option<Au>,
    ) -> Self {
        let grid = style.grid();
        let column = resolve(grid.column_gap(), fonts, width);
        let between_rows = resolve(grid.row_gap(), fonts, height);
        if row {
            return Self {
                main: column,
                cross: between_rows,
            };
        }
        Self {
            main: between_rows,
            cross: column,
        }
    }
}

fn resolve(gap: Length, fonts: FontContext, basis: Option<Au>) -> Au {
    let reference = if gap.is_percentage() {
        basis
    } else {
        Some(Au::ZERO)
    };
    reference
        .and_then(|reference| gap.resolve_to_au(fonts, reference))
        .unwrap_or(Au::ZERO)
        .larger(Au::ZERO)
}

/// The space `gap` takes between `count` neighbours.
pub(super) fn between(gap: Au, count: usize) -> Au {
    let gaps = i32::try_from(count.saturating_sub(1)).unwrap_or(i32::MAX);
    Au::from_raw(gap.raw().saturating_mul(gaps))
}
