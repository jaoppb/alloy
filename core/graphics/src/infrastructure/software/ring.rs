//! `StrokeRect`: the coverage of a rounded rectangle less that of its inset.

use super::raster;
use crate::domain::color::Color;
use crate::domain::framebuffer::Framebuffer;
use crate::domain::geometry::{Point, Rect, Size};
use crate::domain::unit::Au;

/// Blends `source` over every pixel of `area` the outline of `shape` covers.
pub(super) fn paint_ring(
    frame: &mut Framebuffer,
    area: Rect,
    (shape, radius): (Rect, Au),
    width: Au,
    source: Color,
) {
    let hole = inset(shape, width);
    let hole_radius = radius.saturating_sub(width);
    let (first_column, last_column) =
        raster::pixel_range(area.min_x(), area.max_x(), frame.width());
    let (first_row, last_row) = raster::pixel_range(area.min_y(), area.max_y(), frame.height());
    for row in first_row..last_row {
        for column in first_column..last_column {
            let outer = coverage(area, (shape, radius), column, row);
            let inner = hole
                .and_then(|hole| Some((hole.intersection(area)?, hole)))
                .map_or(0, |(seen, hole)| {
                    coverage(seen, (hole, hole_radius), column, row)
                });
            blend(frame, source, outer.saturating_sub(inner), column, row);
        }
    }
}

/// `shape` shrunk by `width` on every side; `None` when nothing is left.
fn inset(shape: Rect, width: Au) -> Option<Rect> {
    let twice = width.saturating_add(width);
    let size = Size::new(
        shape.size().width().saturating_sub(twice),
        shape.size().height().saturating_sub(twice),
    )?;
    let origin = Point::new(
        shape.min_x().saturating_add(width),
        shape.min_y().saturating_add(width),
    );
    Some(Rect::new(origin, size))
}

fn coverage(area: Rect, (shape, radius): (Rect, Au), column: u32, row: u32) -> u32 {
    let clipped = raster::rect_coverage(area, column, row);
    if clipped == 0 {
        return 0;
    }
    let rounded = raster::corner_coverage(shape, radius, column, row);
    super::scale_by_full(clipped, rounded)
}

fn blend(frame: &mut Framebuffer, source: Color, coverage: u32, column: u32, row: u32) {
    if coverage == 0 {
        return;
    }
    let Some(destination) = frame.pixel(column, row) else {
        return;
    };
    frame.set_pixel(
        column,
        row,
        raster::blend_over(destination, source, coverage),
    );
}
