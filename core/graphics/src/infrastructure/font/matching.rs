//! Choosing a face within one family (CSS Fonts L4 §5.2): width first, normal
//! before condensed or expanded, then slant, then weight.

use crate::domain::font_request::{FaceSlant, FaceWeight};
use crate::infrastructure::font::index::{FaceRecord, NORMAL_WIDTH};

/// Of `faces`, the one `weight` and `slant` select; the first of equals.
pub(super) fn best<'index>(
    faces: impl Iterator<Item = (usize, &'index FaceRecord)>,
    weight: FaceWeight,
    slant: FaceSlant,
) -> Option<usize> {
    faces
        .min_by_key(|(_, face)| {
            (
                width_rank(face.width),
                slant_rank(face.slant, slant),
                weight_rank(nearest_weight(face, weight), weight.get()),
            )
        })
        .map(|(position, _)| position)
}

/// The weight `face` comes closest to `wanted` with: its own, or for a variable
/// face the point of its axis nearest to it.
fn nearest_weight(face: &FaceRecord, wanted: FaceWeight) -> u16 {
    let Some(axis) = face.weight_axis else {
        return face.weight.get();
    };
    wanted.get().clamp(axis.minimum, axis.maximum)
}

/// Narrower faces, widest first, before wider ones, narrowest first.
const fn width_rank(width: u16) -> (u8, u16) {
    if width <= NORMAL_WIDTH {
        return (0, NORMAL_WIDTH.saturating_sub(width));
    }
    (1, width.saturating_sub(NORMAL_WIDTH))
}

const fn slant_rank(face: FaceSlant, wanted: FaceSlant) -> u8 {
    use FaceSlant::{Italic, Normal, Oblique};
    match (wanted, face) {
        (Italic, Italic) | (Oblique, Oblique) | (Normal, Normal) => 0,
        (Italic | Normal, Oblique) | (Oblique, Italic) => 1,
        (Italic | Oblique, Normal) | (Normal, Italic) => 2,
    }
}

/// How far down the search for `wanted` a face of weight `face` comes.
const fn weight_rank(face: u16, wanted: u16) -> (u8, u16) {
    let above = face.saturating_sub(wanted);
    let below = wanted.saturating_sub(face);
    match wanted {
        400..=500 if face >= wanted && face <= 500 => (0, above),
        400..=500 if face < wanted => (1, below),
        400..=500 => (2, above),
        ..400 if face <= wanted => (0, below),
        ..400 => (1, above),
        _ if face >= wanted => (0, above),
        _ => (1, below),
    }
}

/// The `wght` setting a variable face is drawn at for `wanted`: rounded to a
/// multiple of 100 and held within the axis, so one face has at most ten.
pub(super) fn weight_setting(face: &FaceRecord, wanted: FaceWeight) -> Option<u16> {
    face.weight_axis.map(|axis| {
        let hundreds = wanted.get().saturating_add(50) / 100;
        hundreds
            .saturating_mul(100)
            .clamp(axis.minimum, axis.maximum)
    })
}

#[cfg(test)]
mod tests {
    use super::weight_rank;

    /// The weights of `installed` in the order they are tried for `wanted`.
    fn order(wanted: u16) -> Vec<u16> {
        let mut installed = vec![100, 200, 300, 400, 500, 600, 700, 800, 900];
        installed.sort_by_key(|face| weight_rank(*face, wanted));
        installed
    }

    #[test]
    fn every_weight_range_searches_in_its_own_order() {
        assert_eq!(order(400), [400, 500, 300, 200, 100, 600, 700, 800, 900]);
        assert_eq!(order(450), [500, 400, 300, 200, 100, 600, 700, 800, 900]);
        assert_eq!(order(500), [500, 400, 300, 200, 100, 600, 700, 800, 900]);
        assert_eq!(order(300), [300, 200, 100, 400, 500, 600, 700, 800, 900]);
        assert_eq!(order(600), [600, 700, 800, 900, 500, 400, 300, 200, 100]);
        assert_eq!(order(900), [900, 800, 700, 600, 500, 400, 300, 200, 100]);
    }
}
