//! The clip stack, kept already intersected so a draw pays for one rectangle
//! however deeply its clips nest.

use crate::domain::geometry::Rect;
use crate::infrastructure::software::raster;

/// Every clip in force, each entry narrowed by the ones below it; `None` when
/// nothing survives.
#[derive(Clone, Debug, Default)]
pub(super) struct ClipStack(Vec<Option<Rect>>);

impl ClipStack {
    pub(super) fn push(&mut self, region: Rect) {
        let narrowed = self.clipped(region);
        self.0.push(narrowed);
    }

    pub(super) fn pop(&mut self) {
        self.0.pop();
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// How much of pixel `(column, row)` the clips in force let through, in
    /// `0..=4096`.
    pub(super) fn coverage(&self, column: u32, row: u32) -> u32 {
        self.0.last().map_or(raster::FULL_COVERAGE, |current| {
            current.map_or(0, |clip| raster::rect_coverage(clip, column, row))
        })
    }

    /// Whether no clip edge crosses the pixels of `columns` × `rows`. The clip
    /// is one rectangle, so covering two opposite corners covers all between.
    pub(super) fn leaves_whole(&self, columns: (u32, u32), rows: (u32, u32)) -> bool {
        let first = self.coverage(columns.0, rows.0);
        let last = self.coverage(columns.1.saturating_sub(1), rows.1.saturating_sub(1));
        first == raster::FULL_COVERAGE && last == raster::FULL_COVERAGE
    }

    /// `rect` narrowed by every clip in force, or `None` when nothing survives.
    pub(super) fn clipped(&self, rect: Rect) -> Option<Rect> {
        self.0.last().map_or(Some(rect), |current| {
            current.and_then(|clip| rect.intersection(clip))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ClipStack;
    use crate::domain::geometry::{Point, Rect, Size};
    use crate::domain::unit::Au;

    fn au(pixels: i32) -> Au {
        Au::from_whole_px(pixels).expect("in range")
    }

    #[test]
    fn a_clip_leaves_whole_only_what_it_covers_at_both_corners() {
        let mut clips = ClipStack::default();
        let size = Size::new(au(10), au(10)).expect("positive");
        clips.push(Rect::new(Point::new(au(2), au(2)), size));

        assert!(clips.leaves_whole((2, 12), (2, 12)));
        assert!(!clips.leaves_whole((1, 12), (2, 12)), "cut on the left");
        assert!(!clips.leaves_whole((2, 13), (2, 12)), "cut on the right");
        assert!(!clips.leaves_whole((2, 12), (2, 13)), "cut at the bottom");
    }
}
