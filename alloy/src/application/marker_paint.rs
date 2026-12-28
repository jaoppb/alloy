//! Draws a list marker's shape into the square layout gave it (issue #71).
//! Numbers and strings are ordinary text and are painted as such.

use css::MarkerShape;
use graphics::{Color, DisplayListBuilder, GraphicsError, Px, PxRect, Rect};

/// `shape`, filling `area` in `color`.
pub fn paint_marker(
    shape: MarkerShape,
    square: Rect,
    color: Color,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let square = Square::of(square);
    let side = square.side;
    // An ellipsis leaves the markers it removed an empty square.
    if side <= 0.0 {
        return Ok(());
    }
    let area = square.slice(0.0, 0.0, side, side);
    let round = Px::new(side / 2.0);
    match shape {
        MarkerShape::Disc => builder.draw_rounded_rect(area, color, round),
        MarkerShape::Circle => {
            let outline = Px::new((side / 6.0).max(1.0));
            builder.stroke_rounded_rect(area, color, round, outline)
        }
        MarkerShape::DisclosureClosed => right_triangle(&square, color, builder),
        MarkerShape::DisclosureOpen => down_triangle(&square, color, builder),
        _ => builder.draw_rect(area, color),
    }
}

/// Where a marker's square starts, and its side.
struct Square {
    left: f32,
    top: f32,
    side: f32,
}

impl Square {
    fn of(square: Rect) -> Self {
        Self {
            left: square.min_x().to_px().get(),
            top: square.min_y().to_px().get(),
            side: square.size().width().to_px().get(),
        }
    }

    /// The part of the square `width` by `height`, `right` and `down` from its
    /// corner.
    fn slice(&self, right: f32, down: f32, width: f32, height: f32) -> PxRect {
        PxRect::new(
            Px::new(self.left + right),
            Px::new(self.top + down),
            Px::new(width),
            Px::new(height),
        )
    }
}

/// A triangle pointing right: one row of pixels at a time, each as long as the
/// triangle is there.
fn right_triangle(
    square: &Square,
    color: Color,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    for (start, thickness, length) in slices(square.side) {
        builder.draw_rect(square.slice(0.0, start, length, thickness), color)?;
    }
    Ok(())
}

/// A triangle pointing down, one column at a time.
fn down_triangle(
    square: &Square,
    color: Color,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    for (start, thickness, length) in slices(square.side) {
        builder.draw_rect(square.slice(start, 0.0, thickness, length), color)?;
    }
    Ok(())
}

/// The most slices a triangle is made of. A font size has no limit, and the
/// list of commands must not grow with it.
const MOST_SLICES: u16 = 256;

/// `(start, thickness, length)` of each slice across a triangle as tall as its
/// `base`: longest in the middle of it. A slice is one pixel thick, or as many
/// whole pixels as keep them within [`MOST_SLICES`].
fn slices(base: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    let half = base / 2.0;
    let step = (base / f32::from(MOST_SLICES)).ceil().max(1.0);
    (0..MOST_SLICES)
        .map(move |index| f32::from(index) * step)
        .take_while(move |&start| start < base)
        .map(move |start| {
            let thickness = (base - start).min(step);
            let middle = start + thickness / 2.0;
            let reach = 1.0 - ((middle - half) / half).abs();
            (start, thickness, base * reach)
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::float_cmp)]

    use super::{MOST_SLICES, slices};

    #[test]
    fn a_triangle_of_any_size_is_a_bounded_number_of_slices_covering_it() {
        for base in [
            0.5_f32,
            8.0,
            256.0,
            257.0,
            65_536.0,
            100_000.0,
            33_554_432.0,
        ] {
            let cut: Vec<_> = slices(base).collect();
            let covered: f32 = cut.iter().map(|&(_, thickness, _)| thickness).sum();

            assert!(
                cut.len() <= usize::from(MOST_SLICES),
                "{base}: {}",
                cut.len()
            );
            assert_eq!(covered, base, "{base}");
        }
    }

    #[test]
    fn a_small_triangle_has_one_slice_for_each_pixel() {
        assert_eq!(slices(8.0).count(), 8);
    }
}
