//! [`FontContext`] — the two font sizes a font-relative length resolves
//! against (CSS Values L4 §6.1.1).
//!
//! The sizes are two different types, so a caller cannot swap them.

use graphics::Au;

use crate::domain::computed::style::INITIAL_FONT_SIZE;

/// The font size `em` resolves against: the element's own computed
/// `font-size` — or, while `font-size` itself is being computed, the parent's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementFontSize(Au);

impl ElementFontSize {
    /// The `initial` `16px`.
    pub const INITIAL: Self = Self(INITIAL_FONT_SIZE);

    #[must_use]
    pub const fn new(size: Au) -> Self {
        Self(size)
    }

    #[must_use]
    pub const fn get(self) -> Au {
        self.0
    }
}

/// The font size `rem` resolves against: the root element's computed
/// `font-size` — or the initial value while the root's own `font-size` is
/// being computed, and in a media query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RootFontSize(Au);

impl RootFontSize {
    /// The `initial` `16px`.
    pub const INITIAL: Self = Self(INITIAL_FONT_SIZE);

    #[must_use]
    pub const fn new(size: Au) -> Self {
        Self(size)
    }

    #[must_use]
    pub const fn get(self) -> Au {
        self.0
    }
}

/// Both sizes a font-relative length may need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontContext {
    element: ElementFontSize,
    root: RootFontSize,
}

impl FontContext {
    /// Both sizes `initial`: what the root element's own `font-size` and a
    /// media query resolve against.
    pub const INITIAL: Self = Self::new(ElementFontSize::INITIAL, RootFontSize::INITIAL);

    #[must_use]
    pub const fn new(element: ElementFontSize, root: RootFontSize) -> Self {
        Self { element, root }
    }

    #[must_use]
    pub const fn element(self) -> ElementFontSize {
        self.element
    }

    #[must_use]
    pub const fn root(self) -> RootFontSize {
        self.root
    }
}
