//! Border color types (`border-color`, `border-top-color`, etc.).

use crate::domain::color::{ColorOrCurrent, CssColor};

/// The color of a box border (CSS Backgrounds & Borders L3 §4.1).
pub type BorderColor = ColorOrCurrent;

/// A quartet of border colours for the four sides of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct BorderColorEdges {
    top: BorderColor,
    right: BorderColor,
    bottom: BorderColor,
    left: BorderColor,
}

impl BorderColorEdges {
    /// All four sides `currentColor` (CSS `initial` value).
    pub const CURRENT_COLOR: Self = Self::uniform(BorderColor::CurrentColor);

    /// All four sides opaque black.
    pub const BLACK: Self = Self::uniform(BorderColor::Color(CssColor::BLACK));

    /// Distinct colours per side.
    #[must_use]
    pub const fn new(
        top: BorderColor,
        right: BorderColor,
        bottom: BorderColor,
        left: BorderColor,
    ) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    /// The same colour on every side.
    #[must_use]
    pub const fn uniform(color: BorderColor) -> Self {
        Self::new(color, color, color, color)
    }

    #[must_use]
    pub const fn top(self) -> BorderColor {
        self.top
    }

    #[must_use]
    pub const fn right(self) -> BorderColor {
        self.right
    }

    #[must_use]
    pub const fn bottom(self) -> BorderColor {
        self.bottom
    }

    #[must_use]
    pub const fn left(self) -> BorderColor {
        self.left
    }

    #[must_use]
    pub const fn with_top(self, top: BorderColor) -> Self {
        Self { top, ..self }
    }

    #[must_use]
    pub const fn with_right(self, right: BorderColor) -> Self {
        Self { right, ..self }
    }

    #[must_use]
    pub const fn with_bottom(self, bottom: BorderColor) -> Self {
        Self { bottom, ..self }
    }

    #[must_use]
    pub const fn with_left(self, left: BorderColor) -> Self {
        Self { left, ..self }
    }
}

impl Default for BorderColorEdges {
    fn default() -> Self {
        Self::CURRENT_COLOR
    }
}
