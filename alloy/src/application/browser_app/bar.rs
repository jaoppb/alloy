//! The pointer over the chrome: what `core/ui` needs to read it, the text
//! layout of the address bar included.

use graphics::{Au, FontProvider, RenderBackend};
use ui::{BarLayout, UiController, UiEffects, UiRenderTree};
use window::{CursorIcon, PhysicalPosition};

use super::BrowserApp;
use crate::application::button_press::ButtonPress;
use crate::application::compositor::Damage;
use crate::application::ports::{FetchExecutor, IdlePause};

impl<F, X, W, B> BrowserApp<F, X, W, B>
where
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    /// Lets the chrome act with the address bar's layout at hand.
    fn with_bar(
        &mut self,
        act: impl FnOnce(&mut UiController, &UiRenderTree, &BarLayout<'_, F>) -> UiEffects,
    ) -> UiEffects {
        let width = Au::from_surface_length(self.viewport.width()).unwrap_or(Au::ZERO);
        let font = self.services.font_provider().as_ref();
        let layout = BarLayout::new(self.theme.omnibox(), width, font);
        act(&mut self.ui, &self.ui_tree, &layout)
    }

    /// Dispatches a primary-button press at `position` through the chrome.
    pub(crate) fn handle_press(&mut self, position: PhysicalPosition, press: ButtonPress) {
        let at = self.clock.elapsed();
        let effects = self.with_bar(|ui, tree, layout| {
            ui.handle_press(tree, position, press.modifiers(), at, layout)
        });
        self.executor().execute_ui(effects);
    }

    /// Whether the primary button is down on something.
    pub(crate) const fn pointer_is_held(&self) -> bool {
        self.ui.pointer_held_on().is_some()
    }

    pub(crate) fn drag_pointer(&mut self, position: PhysicalPosition) {
        let effects = self.with_bar(|ui, tree, layout| ui.pointer_dragged(tree, position, layout));
        self.executor().execute_ui(effects);
    }

    pub(crate) fn release_pointer(&mut self, position: PhysicalPosition) {
        let effects = self.with_bar(|ui, tree, layout| ui.pointer_released(tree, position, layout));
        self.executor().execute_ui(effects);
    }

    pub(crate) fn lose_pointer(&mut self) {
        let effects = self.with_bar(UiController::pointer_lost);
        self.executor().execute_ui(effects);
    }

    /// Lets a held press repeat; called once a cycle.
    pub(crate) fn tick_pointer(&mut self) {
        let at = self.clock.elapsed();
        let effects = self.with_bar(|ui, tree, layout| ui.pointer_ticked(tree, at, layout));
        self.executor().execute_ui(effects);
    }

    /// Scrolls the address so that the caret shows, before it is painted.
    pub(super) fn reveal_caret(&mut self) {
        self.with_bar(|ui, _, layout| {
            ui.reveal_caret(layout);
            UiEffects::none()
        });
    }

    /// Damages the scrollbars, or the chrome, when what is hovered or held on
    /// their buttons changed.
    pub(crate) fn refresh_bar_highlight(&mut self) {
        let buttons = self
            .ui
            .button_highlight(&self.ui_tree, self.pointer_position);
        if buttons != self.button_highlight {
            self.button_highlight = buttons;
            self.damage.record(Damage::Chrome);
        }
        let highlight = self.ui.bar_highlight(&self.ui_tree, self.pointer_position);
        if highlight != self.highlight {
            self.highlight = highlight;
            self.damage.record(Damage::Scroll);
        }
    }

    /// The pointer image to ask the window for, when it changed.
    pub(crate) fn take_cursor(&mut self) -> Option<CursorIcon> {
        let icon = self.ui.cursor(&self.ui_tree, self.pointer_position);
        let changed = icon != self.cursor;
        self.cursor = icon;
        changed.then_some(icon)
    }
}
