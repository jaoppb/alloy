//! [`Limits`] — the used `min-*` / `max-*` boundaries of one axis, as content
//! sizes (CSS 2.2 §10.4, §10.7).

use graphics::Au;

/// The range a content size is clamped into. The minimum wins over a smaller
/// maximum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Limits {
    min: Au,
    max: Option<Au>,
}

impl Limits {
    /// No boundary: a minimum of zero and no maximum.
    pub const NONE: Self = Self {
        min: Au::ZERO,
        max: None,
    };

    pub const fn new(min: Au, max: Option<Au>) -> Self {
        Self { min, max }
    }

    pub const fn min(self) -> Au {
        self.min
    }

    /// `size` clamped by the maximum, then by the minimum.
    pub const fn clamp(self, size: Au) -> Au {
        let capped = match self.max {
            Some(max) => size.smaller(max),
            None => size,
        };
        capped.larger(self.min)
    }
}

/// The [`Limits`] of both axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SizeLimits {
    pub width: Limits,
    pub height: Limits,
}
