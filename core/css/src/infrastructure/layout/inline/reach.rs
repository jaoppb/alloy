//! How far along a line a stretch hyphenated by soft hyphens may start and
//! still fit: worked out once, from the end, so that no unit looks through the
//! ones after it (#531).

use graphics::Au;

use super::fill::{Block, hyphen_of, standing};
use super::piece::Piece;

/// The furthest pen position of a stretch that fits from anywhere.
pub(super) const ANYWHERE: Au = Au::from_raw(i32::MAX);

/// For each of `blocks`, the furthest pen position from which the units it
/// starts, up to the first that ends in no soft hyphen, all fit within `limit`.
pub(super) fn furthest_starts(blocks: &[Block], limit: Au) -> Vec<Au> {
    let mut starts: Vec<Au> = blocks
        .iter()
        .rev()
        .scan(ANYWHERE, |next, block| {
            *next = furthest_start(block, *next, limit);
            Some(*next)
        })
        .collect();
    starts.reverse();
    starts
}

/// The same for `block` alone, the stretch after it starting no further than
/// `next`.
fn furthest_start(block: &Block, next: Au, limit: Au) -> Au {
    let Block::Unit(unit) = block else {
        return ANYWHERE;
    };
    let own = start_ending_by(unit.get(..standing(unit)).unwrap_or_default(), limit);
    if hyphen_of(unit).is_none() || next == ANYWHERE {
        return own;
    }
    own.smaller(start_ending_by(unit, next))
}

/// The furthest pen position from which `pieces` end at or before `end`.
fn start_ending_by(pieces: &[Piece], end: Au) -> Au {
    pieces
        .iter()
        .rev()
        .fold(end, |end, piece| piece.furthest_pen(end))
}
