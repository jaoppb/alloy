//! [`LengthEdges`] — the four sides of a box property (`margin`, `padding`)
//! before resolution, each a [`Length`], or for a margin a [`Sizing`] that may
//! be `auto`.

use crate::domain::computed::sizing::Sizing;
use crate::domain::length::Length;

/// The four margins of a box: each a length or `auto`.
pub type MarginEdges = LengthEdges<Sizing>;

/// A `top` / `right` / `bottom` / `left` quartet of author values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LengthEdges<T = Length> {
    top: T,
    right: T,
    bottom: T,
    left: T,
}

impl LengthEdges {
    /// All four sides zero.
    pub const ZERO: Self = Self::uniform(Length::ZERO);

    /// Vertical margins/padding: `top` and `bottom` equal, `right` and `left`
    /// zero — the shorthand the UA rules for `<p>` and `<h1>` use.
    #[must_use]
    pub const fn vertical(length: Length) -> Self {
        Self::new(length, Length::ZERO, length, Length::ZERO)
    }
}

impl LengthEdges<Sizing> {
    /// All four margins zero — the initial value, which is not `auto`.
    pub const NO_MARGIN: Self = Self::uniform(Sizing::Fixed(Length::ZERO));
}

impl<T: Copy> LengthEdges<T> {
    /// Distinct lengths per side.
    #[must_use]
    pub const fn new(top: T, right: T, bottom: T, left: T) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    /// The same length on every side.
    #[must_use]
    pub const fn uniform(length: T) -> Self {
        Self::new(length, length, length, length)
    }

    /// The same quartet with one side replaced — what the `margin-top` /
    /// `padding-left` longhands apply, leaving the other three alone.
    #[must_use]
    pub const fn with_top(self, top: T) -> Self {
        Self { top, ..self }
    }

    #[must_use]
    pub const fn with_right(self, right: T) -> Self {
        Self { right, ..self }
    }

    #[must_use]
    pub const fn with_bottom(self, bottom: T) -> Self {
        Self { bottom, ..self }
    }

    #[must_use]
    pub const fn with_left(self, left: T) -> Self {
        Self { left, ..self }
    }

    #[must_use]
    pub const fn top(self) -> T {
        self.top
    }

    #[must_use]
    pub const fn right(self) -> T {
        self.right
    }

    #[must_use]
    pub const fn bottom(self) -> T {
        self.bottom
    }

    #[must_use]
    pub const fn left(self) -> T {
        self.left
    }
}
