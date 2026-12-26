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

    /// `rect` narrowed by every clip in force, or `None` when nothing survives.
    pub(super) fn clipped(&self, rect: Rect) -> Option<Rect> {
        self.0.last().map_or(Some(rect), |current| {
            current.and_then(|clip| rect.intersection(clip))
        })
    }
}
