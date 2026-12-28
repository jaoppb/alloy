//! [`UiController`] — the chrome's input entry point.

use core::time::Duration;

use clipboard::ClipboardText;
use graphics::Au;
use network::Url;
use platform::HostOs;
use window::{InputText, KeyEvent, Modifiers, PhysicalPosition, PointerButton, ScrollDelta};

use super::input_router::InputRouter;
use super::scroll_steps::{command_scroll, wheel_scroll};
use crate::application::omnibox::OmniboxController;
use crate::domain::input::{
    BrowserCommand, FocusTarget, Keymap, PointerCapture, PointerGesture, UiEffect, UiEffects,
    UiInput,
};
use crate::domain::omnibox::{CutRequest, EditTicket};
use crate::domain::render_tree::{UiHitTarget, UiRenderTree};

/// Owns the chrome's focus and controllers and turns window input into
/// [`UiEffect`]s. Nothing here touches browser state: `alloy` executes the
/// effects (`ADR-0026`).
///
/// Focus is derived from the omnibox rather than stored beside it, so the two
/// cannot disagree: the page holds it whenever the address bar does not.
#[derive(Clone, Debug)]
pub struct UiController {
    router: InputRouter,
    omnibox: OmniboxController,
    pointer: PointerCapture,
}

impl UiController {
    #[must_use]
    pub fn new(keymap: Keymap, host: HostOs) -> Self {
        Self {
            router: InputRouter::new(keymap, host),
            omnibox: OmniboxController::new(),
            pointer: PointerCapture::default(),
        }
    }

    /// Who receives typing right now.
    #[must_use]
    pub const fn focus(&self) -> FocusTarget {
        if self.omnibox.is_focused() {
            FocusTarget::Omnibox
        } else {
            FocusTarget::Content
        }
    }

    #[must_use]
    pub const fn omnibox(&self) -> &OmniboxController {
        &self.omnibox
    }

    /// Shows `url` in the address bar after the browser navigated.
    pub fn reset_to_url(&mut self, url: &Url) {
        self.omnibox.reset_to_url(url);
    }

    /// A page finished loading `url`; an address being typed survives it.
    pub fn show_loaded_url(&mut self, url: &Url) {
        self.omnibox.show_loaded_url(url);
    }

    /// Applies the clipboard's answer to a [`UiEffect::RequestPaste`].
    pub fn paste(&mut self, ticket: EditTicket, text: &ClipboardText) -> UiEffects {
        self.omnibox.paste(ticket, text).into()
    }

    /// Finishes a [`UiEffect::Cut`] the clipboard accepted.
    pub fn finish_cut(&mut self, cut: &CutRequest) -> UiEffects {
        self.omnibox.finish_cut(cut).into()
    }

    /// Replaces the key bindings (init or reload).
    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.router.set_keymap(keymap);
    }

    /// Routes a key event and applies what it resolves to; `tree` says how
    /// tall a page step is.
    pub fn handle_key(&mut self, tree: &UiRenderTree, event: &KeyEvent) -> UiEffects {
        let routed = self.router.route_key(event, self.focus());
        self.carry_out(tree, routed)
    }

    /// Applies what the keymap binds to a press of `button`, wherever the
    /// pointer is. The left button is [`Self::handle_press`]'s.
    pub fn handle_button(
        &mut self,
        tree: &UiRenderTree,
        button: PointerButton,
        modifiers: Modifiers,
    ) -> UiEffects {
        let routed = self.router.route_button(button, modifiers, self.focus());
        self.carry_out(tree, routed)
    }

    fn carry_out(&mut self, tree: &UiRenderTree, input: Option<UiInput>) -> UiEffects {
        match input {
            Some(UiInput::Command(BrowserCommand::GoBack)) => UiEffect::GoBack.into(),
            Some(UiInput::Command(BrowserCommand::GoForward)) => UiEffect::GoForward.into(),
            Some(UiInput::Command(BrowserCommand::Reload)) => UiEffect::Reload.into(),
            Some(UiInput::Command(command)) if command.scrolls() => {
                command_scroll(command, page_height(tree)).into()
            }
            routed => self.apply(routed),
        }
    }

    /// Scrolls the page for a wheel or touchpad movement, whatever has focus,
    /// unless the pointer is over the chrome. A pointer never seen scrolls.
    #[must_use]
    pub fn handle_scroll(
        &self,
        tree: &UiRenderTree,
        delta: ScrollDelta,
        modifiers: Modifiers,
        pointer: Option<PhysicalPosition>,
    ) -> UiEffects {
        let over = pointer.and_then(|position| tree.hit_test(position));
        if matches!(over, Some(UiHitTarget::Omnibox | UiHitTarget::Chrome)) {
            return UiEffects::none();
        }
        wheel_scroll(delta, modifiers).into()
    }

    /// Applies an input-method commit.
    pub fn handle_text_committed(&mut self, text: InputText) -> UiEffects {
        self.apply(Some(InputRouter::route_text(text)))
    }

    /// Resolves a primary-button press at `position` through `tree`, at `at`
    /// on the caller's clock. What was pressed holds the pointer until the
    /// release. A press on the chrome focuses the address bar, a click on the page moves focus
    /// to it (cancelling address editing, which damages the chrome), a click on
    /// a link also asks the browser to follow it.
    pub fn handle_press(
        &mut self,
        tree: &UiRenderTree,
        position: PhysicalPosition,
        at: Duration,
    ) -> UiEffects {
        let target = tree.hit_test(position);
        self.pointer.press(target, position, at);
        match target {
            Some(UiHitTarget::Omnibox | UiHitTarget::Chrome) => self.omnibox.focus().into(),
            Some(UiHitTarget::PageLink(region)) => {
                UiEffects::from(self.omnibox.handle_escape()).then(UiEffect::FollowLink(region))
            }
            Some(UiHitTarget::PageContent) => self.omnibox.handle_escape().into(),
            None => UiEffects::none(),
        }
    }

    /// What the primary button was pressed on, while it is still down.
    #[must_use]
    pub const fn pointer_held_on(&self) -> Option<UiHitTarget> {
        self.pointer.target()
    }

    /// The pointer moved with the button down, inside the window or not.
    pub fn pointer_dragged(&mut self, position: PhysicalPosition) -> Option<PointerGesture> {
        self.pointer.drag(position)
    }

    /// The primary button came up.
    pub fn pointer_released(&mut self, position: PhysicalPosition) -> Option<PointerGesture> {
        self.pointer.release(position)
    }

    /// The window lost the pointer: the release will not come.
    pub fn pointer_lost(&mut self) -> Option<PointerGesture> {
        self.pointer.cancel()
    }

    /// Time passed, for what repeats while the button is held still.
    pub fn pointer_ticked(&mut self, at: Duration) -> Option<PointerGesture> {
        self.pointer.tick(at)
    }

    /// Hands typing and editing to the omnibox, which ignores them unless it
    /// holds focus; a command is the browser's whatever has focus.
    fn apply(&mut self, input: Option<UiInput>) -> UiEffects {
        input.map_or_else(UiEffects::none, |input| {
            self.omnibox.handle_input(&input).into()
        })
    }
}

/// The rows the page has, or none when the window cannot hold any.
fn page_height(tree: &UiRenderTree) -> Au {
    let rows = tree.content_size().ok().flatten();
    rows.and_then(|size| Au::from_surface_length(size.height()))
        .unwrap_or(Au::ZERO)
}
