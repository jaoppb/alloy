//! [`UiController`] — the chrome's input entry point.

use core::ops::Range;
use core::time::Duration;

use clipboard::ClipboardText;
use graphics::{Au, FontProvider, Rect};
use network::Url;
use platform::HostOs;
use region::ScrollAxis;
use window::{
    CursorIcon, InputText, KeyEvent, Modifiers, PhysicalPosition, PointerButton, ScrollDelta,
};

use super::bar_pointer::BarPointer;
use super::button_pointer::ButtonPointer;
use super::input_router::InputRouter;
use super::scroll_steps::{command_scroll, wheel_scroll};
use super::scrollbar_pointer::ScrollbarPointer;
use crate::application::omnibox::{BarLayout, BarView, OmniboxController};
use crate::domain::input::{
    BrowserCommand, FocusTarget, Keymap, PointerCapture, PointerGesture, PointerPhase, UiEffect,
    UiEffects, UiInput,
};
use crate::domain::navigation::{ButtonHighlight, NavigationFacts};
use crate::domain::omnibox::{
    CursorPosition, CutRequest, EditJournal, EditTicket, OmniboxState, TextEdit,
};
use crate::domain::render_tree::{UiHitTarget, UiRenderTree, snapped_raw_au};
use crate::domain::scrollbar::BarHighlight;

/// What of the address bar's state the eye sees change.
type Shown = (bool, Option<Range<usize>>, CursorPosition, Au);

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
    bar: BarPointer,
    scrollbar: ScrollbarPointer,
    button: ButtonPointer,
    navigation: NavigationFacts,
}

impl UiController {
    #[must_use]
    pub fn new(keymap: Keymap, host: HostOs) -> Self {
        Self {
            router: InputRouter::new(keymap, host),
            omnibox: OmniboxController::new(),
            pointer: PointerCapture::default(),
            bar: BarPointer::default(),
            scrollbar: ScrollbarPointer::default(),
            button: ButtonPointer::default(),
            navigation: NavigationFacts::default(),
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

    /// Reads keys by the rules of `host`.
    pub const fn set_host(&mut self, host: HostOs) {
        self.router.set_host(host);
    }

    /// What the navigation buttons can do with the page.
    #[must_use]
    pub const fn navigation(&self) -> NavigationFacts {
        self.navigation
    }

    /// Takes what the page now allows, and answers with chrome damage if the
    /// buttons change.
    pub fn set_navigation(&mut self, facts: NavigationFacts) -> UiEffects {
        if self.navigation == facts {
            return UiEffects::none();
        }
        self.navigation = facts;
        UiEffect::ChromeDamaged.into()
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
            Some(UiInput::Command(BrowserCommand::Stop)) => UiEffect::Stop.into(),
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
        if matches!(
            over,
            Some(UiHitTarget::Omnibox | UiHitTarget::Button(_) | UiHitTarget::Chrome)
        ) {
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
    /// release. A press on the address bar places the caret or selects, one on
    /// the rest of the chrome focuses it, one on the page moves focus there
    /// (cancelling address editing, which damages the chrome), and one on a
    /// link also asks the browser to follow it. One on a scrollbar scrolls, and
    /// one on a navigation button waits for the release; both leave the focus
    /// where it is.
    pub fn handle_press<F: FontProvider>(
        &mut self,
        tree: &UiRenderTree,
        position: PhysicalPosition,
        modifiers: Modifiers,
        at: Duration,
        layout: &BarLayout<'_, F>,
    ) -> UiEffects {
        let target = tree.hit_test(position);
        self.pointer.press(target, position, at);
        if target != Some(UiHitTarget::Omnibox) {
            self.bar.forget();
        }
        match target {
            Some(UiHitTarget::Omnibox) => {
                let extend = modifiers.shift();
                self.point_in_bar(position, layout, |bar, state, view, x| {
                    bar.press(state, view.offset_at(x), position, at, extend);
                })
            }
            Some(UiHitTarget::Button(button)) => {
                self.button.press(button, self.navigation);
                UiEffects::none()
            }
            Some(UiHitTarget::Chrome) => self.omnibox.focus().into(),
            Some(UiHitTarget::PageLink(region)) => {
                UiEffects::from(self.omnibox.handle_escape()).then(UiEffect::FollowLink(region))
            }
            Some(UiHitTarget::PageContent) => self.omnibox.handle_escape().into(),
            Some(UiHitTarget::Scrollbar) => self.scrollbar.press(tree, position),
            None => UiEffects::none(),
        }
    }

    /// Runs what the pointer at `position` does to the address bar, and answers
    /// with chrome damage if that changed what is shown.
    fn point_in_bar<F: FontProvider>(
        &mut self,
        position: PhysicalPosition,
        layout: &BarLayout<'_, F>,
        act: impl FnOnce(&mut BarPointer, &mut OmniboxState, &BarView, f64),
    ) -> UiEffects {
        let Some(x) = snapped_raw_au(position.x()) else {
            return UiEffects::none();
        };
        let Some(view) = self.bar_view(layout) else {
            return UiEffects::none();
        };
        let before = self.shown();
        act(&mut self.bar, self.omnibox.state_mut(), &view, x);
        self.reveal_caret(layout);
        self.damage_since(&before)
    }

    fn bar_view<F: FontProvider>(&self, layout: &BarLayout<'_, F>) -> Option<BarView> {
        match BarView::new(self.omnibox.state(), layout) {
            Ok(view) => view,
            Err(error) => {
                tracing::warn!(%error, "the address bar could not be measured");
                None
            }
        }
    }

    /// Scrolls the address so that the caret is in the box; called before the
    /// chrome is painted.
    pub fn reveal_caret<F: FontProvider>(&mut self, layout: &BarLayout<'_, F>) {
        if let Some(view) = self.bar_view(layout) {
            self.omnibox.state_mut().set_scroll(view.scroll());
        }
    }

    fn shown(&self) -> Shown {
        let state = self.omnibox.state();
        (
            state.is_focused(),
            state.selection(),
            state.cursor_position(),
            state.scroll(),
        )
    }

    fn damage_since(&self, before: &Shown) -> UiEffects {
        if self.shown() == *before {
            return UiEffects::none();
        }
        UiEffect::ChromeDamaged.into()
    }

    /// What the primary button was pressed on, while it is still down.
    #[must_use]
    pub const fn pointer_held_on(&self) -> Option<UiHitTarget> {
        self.pointer.target()
    }

    /// The pointer moved with the button down, inside the window or not.
    pub fn pointer_dragged<F: FontProvider>(
        &mut self,
        tree: &UiRenderTree,
        position: PhysicalPosition,
        layout: &BarLayout<'_, F>,
    ) -> UiEffects {
        let gesture = self.pointer.drag(position);
        self.on_gesture(tree, gesture, layout)
    }

    /// The primary button came up.
    pub fn pointer_released<F: FontProvider>(
        &mut self,
        tree: &UiRenderTree,
        position: PhysicalPosition,
        layout: &BarLayout<'_, F>,
    ) -> UiEffects {
        let gesture = self.pointer.release(position);
        self.on_gesture(tree, gesture, layout)
    }

    /// The window lost the pointer: the release will not come.
    pub fn pointer_lost<F: FontProvider>(
        &mut self,
        tree: &UiRenderTree,
        layout: &BarLayout<'_, F>,
    ) -> UiEffects {
        let gesture = self.pointer.cancel();
        self.on_gesture(tree, gesture, layout)
    }

    /// Time passed, for what repeats while the button is held still.
    pub fn pointer_ticked<F: FontProvider>(
        &mut self,
        tree: &UiRenderTree,
        at: Duration,
        layout: &BarLayout<'_, F>,
    ) -> UiEffects {
        let gesture = self.pointer.tick(at);
        self.on_gesture(tree, gesture, layout)
    }

    /// Gives a held press's movement to what was pressed: the address bar, a
    /// scrollbar or a navigation button.
    fn on_gesture<F: FontProvider>(
        &mut self,
        tree: &UiRenderTree,
        gesture: Option<PointerGesture>,
        layout: &BarLayout<'_, F>,
    ) -> UiEffects {
        let Some(gesture) = gesture else {
            return UiEffects::none();
        };
        match gesture.target() {
            UiHitTarget::Omnibox => {}
            UiHitTarget::Scrollbar => return self.scrollbar.follow(tree, gesture),
            UiHitTarget::Button(_) => {
                return self.button.follow(tree, gesture, self.navigation);
            }
            _ => return UiEffects::none(),
        }
        let position = gesture.position();
        let phase = gesture.phase();
        self.point_in_bar(position, layout, |bar, state, view, x| match phase {
            PointerPhase::Dragged => bar.drag(state, view.offset_at(x), position.x()),
            PointerPhase::Held => bar.hold(state, view, x, position.x()),
            PointerPhase::Released | PointerPhase::Cancelled => bar.end(state),
        })
    }

    /// The scrollbar parts to draw as hovered or pressed, with the pointer at
    /// `pointer`.
    #[must_use]
    pub fn bar_highlight(
        &self,
        tree: &UiRenderTree,
        pointer: Option<PhysicalPosition>,
    ) -> BarHighlight {
        self.scrollbar
            .highlight(tree, self.pointer_held_on(), pointer)
    }

    /// The navigation button to draw as hovered or pressed, with the pointer
    /// at `pointer`.
    #[must_use]
    pub fn button_highlight(
        &self,
        tree: &UiRenderTree,
        pointer: Option<PhysicalPosition>,
    ) -> ButtonHighlight {
        self.button.highlight(tree, self.pointer_held_on(), pointer)
    }

    /// The pointer image for where it is, or for what it is dragging.
    #[must_use]
    pub fn cursor(&self, tree: &UiRenderTree, pointer: Option<PhysicalPosition>) -> CursorIcon {
        let under = || pointer.and_then(|position| tree.hit_test(position));
        match self.pointer_held_on().or_else(under) {
            Some(UiHitTarget::Omnibox) => CursorIcon::Text,
            _ => CursorIcon::Default,
        }
    }

    /// Takes what the address bar has for the undo history.
    pub fn take_journal(&mut self) -> EditJournal {
        self.omnibox.state_mut().take_journal()
    }

    /// Undoes `edit`.
    pub fn revert(&mut self, edit: &TextEdit) -> UiEffects {
        self.omnibox.state_mut().revert(edit);
        UiEffect::ChromeDamaged.into()
    }

    /// Makes an undone `edit` again.
    pub fn reapply(&mut self, edit: &TextEdit) -> UiEffects {
        self.omnibox.state_mut().apply(edit);
        UiEffect::ChromeDamaged.into()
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
    let area = rows
        .and_then(|size| Au::from_surface_length(size.height()))
        .unwrap_or(Au::ZERO);
    let bottom = tree
        .scrollbars()
        .and_then(|bars| bars.strip(ScrollAxis::Horizontal));
    bottom.map_or(area, Rect::min_y)
}
