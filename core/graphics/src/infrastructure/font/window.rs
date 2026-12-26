//! [`CellWindow`] — the part of a glyph's mask that a rectangle meets, so a
//! letter far larger than the window is filled only where it is seen (#57).

use crate::domain::geometry::{Point, Rect};
use crate::domain::unit::{AU_PER_PX, Au};

/// A block of whole-pixel cells of a glyph's mask. Cell `(0, 0)` is the mask's
/// top-left corner, so a windowed fill samples the very points the whole fill
/// does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CellWindow {
    pub(super) first_column: u32,
    pub(super) first_row: u32,
    pub(super) columns: u32,
    pub(super) rows: u32,
}

impl CellWindow {
    /// Every cell of a `width` × `height` mask.
    pub(super) const fn whole(width: u32, height: u32) -> Self {
        Self {
            first_column: 0,
            first_row: 0,
            columns: width,
            rows: height,
        }
    }

    /// The cells of the mask covering `bounds` that meet `area`, one more on
    /// each side so that a pen between pixels loses none. Both rectangles are
    /// relative to the pen. `None` when they do not meet.
    pub(super) fn meeting(bounds: Rect, area: Rect) -> Option<Self> {
        let columns = span(
            (bounds.min_x(), bounds.max_x()),
            (area.min_x(), area.max_x()),
        )?;
        let rows = span(
            (bounds.min_y(), bounds.max_y()),
            (area.min_y(), area.max_y()),
        )?;
        Some(Self {
            first_column: columns.0,
            first_row: rows.0,
            columns: columns.1,
            rows: rows.1,
        })
    }

    /// Where this window's top-left corner is, the whole mask's being `bearing`.
    pub(super) fn bearing(self, bearing: Point) -> Point {
        let column = Au::from_surface_length(self.first_column).unwrap_or(Au::ZERO);
        let row = Au::from_surface_length(self.first_row).unwrap_or(Au::ZERO);
        bearing.translated(column, row)
    }
}

/// The first cell and the number of cells of one axis of `mask` that meet
/// `area`.
fn span(mask: (Au, Au), area: (Au, Au)) -> Option<(u32, u32)> {
    let unit = i64::from(AU_PER_PX);
    let cells = i64::from(mask.1.saturating_sub(mask.0).raw()).div_euclid(unit);
    let from = i64::from(area.0.raw()).saturating_sub(i64::from(mask.0.raw()));
    let to = i64::from(area.1.raw()).saturating_sub(i64::from(mask.0.raw()));
    let first = from.div_euclid(unit).saturating_sub(1).clamp(0, cells);
    let end = to
        .saturating_add(unit.saturating_sub(1))
        .div_euclid(unit)
        .saturating_add(1)
        .clamp(0, cells);
    let count = end.saturating_sub(first);
    if count <= 0 {
        return None;
    }
    Some((u32::try_from(first).ok()?, u32::try_from(count).ok()?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::CellWindow;
    use crate::domain::geometry::{Point, Rect, Size};
    use crate::domain::unit::Au;

    fn rect(left: i32, top: i32, width: i32, height: i32) -> Rect {
        let au = |pixels| Au::from_whole_px(pixels).expect("in range");
        let size = Size::new(au(width), au(height)).expect("positive");
        Rect::new(Point::new(au(left), au(top)), size)
    }

    #[test]
    fn a_window_takes_the_cells_met_and_one_more_on_each_side() {
        let window = CellWindow::meeting(rect(0, -100, 100, 100), rect(10, -50, 5, 5));

        assert_eq!(
            window,
            Some(CellWindow {
                first_column: 9,
                first_row: 49,
                columns: 7,
                rows: 7,
            })
        );
    }

    #[test]
    fn a_window_stays_inside_the_mask() {
        let mask = rect(0, 0, 10, 10);

        let whole = CellWindow::meeting(mask, rect(-5, -5, 50, 50));
        assert_eq!(whole, Some(CellWindow::whole(10, 10)));
        assert_eq!(CellWindow::meeting(mask, rect(40, 0, 5, 5)), None);
    }
}
