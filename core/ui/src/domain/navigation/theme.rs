//! Sizes and colours of the buttons, and where they stand in the chrome.

use graphics::{AU_PER_PX, Au, Color, Point, Rect, Size};

use super::button::NavigationButton;

/// Visual styling of the navigation buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavigationTheme {
    side: Au,
    gap: Au,
    margin: Au,
    /// Between the last button and the address bar.
    spacing: Au,
    /// The buttons are left out rather than make the address bar narrower.
    minimum_bar: Au,
    radius: Au,
    hovered: Color,
    pressed: Color,
    icon: Color,
    icon_disabled: Color,
}

impl NavigationTheme {
    pub const DEFAULT: Self = Self {
        side: Au::from_raw(28 * AU_PER_PX),
        gap: Au::from_raw(2 * AU_PER_PX),
        margin: Au::from_raw(8 * AU_PER_PX),
        spacing: Au::from_raw(8 * AU_PER_PX),
        minimum_bar: Au::from_raw(120 * AU_PER_PX),
        radius: Au::from_raw(6 * AU_PER_PX),
        hovered: Color::rgb(220, 222, 226),
        pressed: Color::rgb(191, 194, 200),
        icon: Color::rgb(75, 78, 84),
        icon_disabled: Color::rgb(186, 188, 192),
    };

    #[must_use]
    pub const fn side(&self) -> Au {
        self.side
    }

    #[must_use]
    pub const fn radius(&self) -> Au {
        self.radius
    }

    #[must_use]
    pub const fn hovered(&self) -> Color {
        self.hovered
    }

    #[must_use]
    pub const fn pressed(&self) -> Color {
        self.pressed
    }

    #[must_use]
    pub const fn icon(&self) -> Color {
        self.icon
    }

    #[must_use]
    pub const fn icon_disabled(&self) -> Color {
        self.icon_disabled
    }

    /// Where `button` stands in a chrome `width` wide and `height` tall, or
    /// `None` when the buttons are left out for the address bar.
    #[must_use]
    pub fn bounds(
        &self,
        button: NavigationButton,
        width: Au,
        height: Au,
        bar_margin: Au,
    ) -> Option<Rect> {
        self.bar_start(width, bar_margin)?;
        let before = match button {
            NavigationButton::Back => 0,
            NavigationButton::Forward => 1,
            NavigationButton::Reload => 2,
        };
        let step = self.side.saturating_add(self.gap).raw();
        let left = self
            .margin
            .saturating_add(Au::from_raw(step.saturating_mul(before)));
        let top = Au::from_raw(height.saturating_sub(self.side).raw() / 2);
        let size = Size::new(self.side, self.side)?;
        Some(Rect::new(Point::new(left, top), size))
    }

    /// Where the address bar begins beside the buttons, or `None` when a
    /// chrome `width` wide has no room for both.
    #[must_use]
    pub fn bar_start(&self, width: Au, bar_margin: Au) -> Option<Au> {
        let buttons = self.side.raw().saturating_mul(3);
        let gaps = self.gap.raw().saturating_mul(2);
        let start = self
            .margin
            .saturating_add(Au::from_raw(buttons.saturating_add(gaps)))
            .saturating_add(self.spacing);
        let bar = width.saturating_sub(start).saturating_sub(bar_margin);
        (bar >= self.minimum_bar).then_some(start)
    }
}

impl Default for NavigationTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}
