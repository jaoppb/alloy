//! [`Extra`] — the free space of a justified line, split over its gaps.

use graphics::Au;

/// A quantity split evenly over the gaps of one line, remainder first, so the
/// result is exact and deterministic.
#[derive(Clone, Copy)]
pub(super) struct Extra {
    per_gap: i32,
    remainder: i32,
}

impl Extra {
    pub(super) const NONE: Self = Self {
        per_gap: 0,
        remainder: 0,
    };

    pub(super) fn spread(free: Au, gaps: i32) -> Self {
        if gaps <= 0 {
            return Self::NONE;
        }
        let raw = free.raw();
        let per_gap = raw.checked_div(gaps).unwrap_or(0);
        let remainder = raw.checked_rem(gaps).unwrap_or(0);
        Self { per_gap, remainder }
    }

    /// What `count` gaps get together, the first of them being the line's
    /// gap number `first`.
    pub(super) fn over(self, first: i32, count: i32) -> Au {
        let bonus = self.remainder.saturating_sub(first).clamp(0, count);
        Au::from_raw(self.per_gap.saturating_mul(count).saturating_add(bonus))
    }
}
