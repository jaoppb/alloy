//! Declarative painting of the buttons into the chrome's display list.

use graphics::{AU_PER_PX, Au, Color, DisplayListBuilder, GraphicsError, PxRect, Rect};

use super::icons::{self, Stroke};
use crate::domain::navigation::{ButtonAction, ButtonHighlight, NavigationButton, NavigationFacts};
use crate::domain::theme::OmniboxTheme;

/// Paints the buttons over a chrome `width` wide; nothing when they are left
/// out.
///
/// # Errors
///
/// [`GraphicsError`] when the builder refuses a rectangle.
pub fn paint_navigation(
    theme: &OmniboxTheme,
    width: Au,
    facts: NavigationFacts,
    highlight: ButtonHighlight,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    NavigationButton::ALL.into_iter().try_for_each(|button| {
        let Some(bounds) = theme.button_bounds(button, width) else {
            return Ok(());
        };
        let look = Look {
            theme,
            button,
            action: facts.action(button),
            highlight,
        };
        look.paint(bounds, builder)
    })
}

struct Look<'a> {
    theme: &'a OmniboxTheme,
    button: NavigationButton,
    /// `None` for a disabled button.
    action: Option<ButtonAction>,
    highlight: ButtonHighlight,
}

impl Look<'_> {
    fn paint(&self, bounds: Rect, builder: &mut DisplayListBuilder) -> Result<(), GraphicsError> {
        let navigation = self.theme.navigation();
        if let Some(background) = self.background() {
            let area = PxRect::new(
                bounds.min_x().to_px(),
                bounds.min_y().to_px(),
                bounds.size().width().to_px(),
                bounds.size().height().to_px(),
            );
            builder.draw_rounded_rect(area, background, navigation.radius().to_px())?;
        }
        let colour = match self.action {
            Some(_) => navigation.icon(),
            None => navigation.icon_disabled(),
        };
        match self.shape() {
            ButtonAction::Back => draw(icons::BACK, bounds, colour, builder),
            ButtonAction::Forward => draw(icons::FORWARD, bounds, colour, builder),
            ButtonAction::Reload => draw(icons::RELOAD, bounds, colour, builder),
            ButtonAction::Stop => draw(icons::STOP, bounds, colour, builder),
        }
    }

    /// The icon: a disabled button shows what it would do.
    fn shape(&self) -> ButtonAction {
        self.action.unwrap_or(match self.button {
            NavigationButton::Back => ButtonAction::Back,
            NavigationButton::Forward => ButtonAction::Forward,
            NavigationButton::Reload => ButtonAction::Reload,
        })
    }

    fn background(&self) -> Option<Color> {
        self.action?;
        let navigation = self.theme.navigation();
        if self.highlight.pressed() == Some(self.button) {
            return Some(navigation.pressed());
        }
        (self.highlight.hovered() == Some(self.button)).then(|| navigation.hovered())
    }
}

fn draw(
    strokes: &[Stroke],
    bounds: Rect,
    colour: Color,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let pixels = |count: i32| Au::from_raw(count.saturating_mul(AU_PER_PX));
    strokes.iter().try_for_each(|&(left, top, width, height)| {
        let area = PxRect::new(
            bounds.min_x().saturating_add(pixels(left)).to_px(),
            bounds.min_y().saturating_add(pixels(top)).to_px(),
            pixels(width).to_px(),
            pixels(height).to_px(),
        );
        builder.draw_rect(area, colour)
    })
}
