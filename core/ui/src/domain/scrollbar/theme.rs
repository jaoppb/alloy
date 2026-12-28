//! Colours and sizes of the scrollbars.

use graphics::{AU_PER_PX, Au, Color};

/// Visual styling of the page's scrollbars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarTheme {
    thickness: Au,
    minimum_handle: Au,
    handle_inset: Au,
    handle_radius: Au,
    track: Color,
    button_hovered: Color,
    button_pressed: Color,
    handle: Color,
    handle_hovered: Color,
    handle_pressed: Color,
    arrow: Color,
    arrow_disabled: Color,
}

impl ScrollbarTheme {
    pub const DEFAULT: Self = Self {
        thickness: Au::from_raw(15 * AU_PER_PX),
        minimum_handle: Au::from_raw(30 * AU_PER_PX),
        handle_inset: Au::from_raw(2 * AU_PER_PX),
        handle_radius: Au::from_raw(4 * AU_PER_PX),
        track: Color::rgb(243, 244, 246),
        button_hovered: Color::rgb(220, 222, 226),
        button_pressed: Color::rgb(191, 194, 200),
        handle: Color::rgb(193, 195, 199),
        handle_hovered: Color::rgb(156, 159, 165),
        handle_pressed: Color::rgb(112, 115, 122),
        arrow: Color::rgb(75, 78, 84),
        arrow_disabled: Color::rgb(186, 188, 192),
    };

    /// How wide a strip is, and how long an arrow button.
    #[must_use]
    pub const fn thickness(&self) -> Au {
        self.thickness
    }

    /// The shortest a handle gets, however long the page.
    #[must_use]
    pub const fn minimum_handle(&self) -> Au {
        self.minimum_handle
    }

    /// The gap between a handle and the sides of its strip.
    #[must_use]
    pub const fn handle_inset(&self) -> Au {
        self.handle_inset
    }

    #[must_use]
    pub const fn handle_radius(&self) -> Au {
        self.handle_radius
    }

    #[must_use]
    pub const fn track(&self) -> Color {
        self.track
    }

    #[must_use]
    pub const fn button_hovered(&self) -> Color {
        self.button_hovered
    }

    #[must_use]
    pub const fn button_pressed(&self) -> Color {
        self.button_pressed
    }

    #[must_use]
    pub const fn handle(&self) -> Color {
        self.handle
    }

    #[must_use]
    pub const fn handle_hovered(&self) -> Color {
        self.handle_hovered
    }

    #[must_use]
    pub const fn handle_pressed(&self) -> Color {
        self.handle_pressed
    }

    #[must_use]
    pub const fn arrow(&self) -> Color {
        self.arrow
    }

    /// The arrow of a bar with nothing to scroll.
    #[must_use]
    pub const fn arrow_disabled(&self) -> Color {
        self.arrow_disabled
    }
}

impl Default for ScrollbarTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}
