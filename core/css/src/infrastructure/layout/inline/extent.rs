//! [`Extent`] — how much of a line box's height a font, or an atomic inline,
//! asks for on each side of the baseline (CSS 2.1 §10.8.1).

use graphics::{Au, FaceMetrics};

/// A reach above and below the baseline. Half-leading is negative under a
/// `line-height` smaller than the face, so either side may be too.
#[derive(Clone, Copy)]
pub(super) struct Extent {
    above: Au,
    below: Au,
}

impl Extent {
    /// The inline box of a font set at `line_height`, `None` being `normal`:
    /// the face's ascent, descent and line gap. The leading, what the line
    /// height leaves over `ascent + descent`, goes half above and half below,
    /// the odd `Au` below.
    pub(super) const fn of_font(face: FaceMetrics, line_height: Option<Au>) -> Self {
        let height = match line_height {
            Some(height) => height,
            None => face.line_height(),
        };
        let content = face.ascent().saturating_add(face.descent());
        let leading = height.saturating_sub(content);
        let above = face
            .ascent()
            .saturating_add(Au::from_raw(leading.raw().div_euclid(2)));
        Self {
            above,
            below: height.saturating_sub(above),
        }
    }

    /// A box sitting on the baseline, `height` tall: an atomic inline's margin
    /// box.
    pub(super) const fn on_baseline(height: Au) -> Self {
        Self {
            above: height,
            below: Au::ZERO,
        }
    }

    /// The reach that holds both.
    pub(super) const fn max(self, other: Self) -> Self {
        Self {
            above: self.above.larger(other.above),
            below: self.below.larger(other.below),
        }
    }

    /// This reach, grown to hold `other` if there is one.
    pub(super) fn holding(self, other: Option<Self>) -> Self {
        other.map_or(self, |other| self.max(other))
    }

    pub(super) const fn above(self) -> Au {
        self.above
    }

    pub(super) const fn height(self) -> Au {
        self.above.saturating_add(self.below)
    }
}
