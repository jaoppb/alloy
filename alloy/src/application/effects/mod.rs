//! The one place the chrome and the browsing context meet (`ADR-0026`).
//!
//! `core/ui` and `core/browser` are siblings that return effects and never call
//! each other; [`EffectExecutor`] reads each effect and mutates the other side.
//! It borrows exactly what it mediates for the duration of one dispatch and
//! owns nothing, so durable state stays with whoever built the borrows.

use browser::{BrowserEffect, BrowsingContext, Effects, FetchResult, MarkupDiscoverer};
use clipboard::ClipboardText;
use history::UndoManager;
use network::Url;
use ui::{CutRequest, NavigationFacts, TextEdit, UiController, UiEffect, UiEffects};

use crate::application::clipboard_access::{ClipboardAccess, ClipboardReply, NoClipboard};
use crate::application::compositor::{Damage, PendingDamage};
use crate::application::pending_title::PendingTitle;
use crate::application::ports::FetchExecutor;

#[cfg(test)]
mod tests;

/// Carries out [`UiEffect`]s and [`BrowserEffect`]s against the borrowed state.
pub struct EffectExecutor<'a, X> {
    browsing: &'a mut BrowsingContext<MarkupDiscoverer>,
    ui: &'a mut UiController,
    damage: &'a mut PendingDamage,
    title: &'a mut PendingTitle,
    fetcher: &'a X,
    /// The application's undo history: edits are recorded here and handed
    /// back to whoever made them.
    edits: &'a mut UndoManager<TextEdit>,
    clipboard: &'a dyn ClipboardAccess,
}

impl<'a, X: FetchExecutor> EffectExecutor<'a, X> {
    pub const fn new(
        browsing: &'a mut BrowsingContext<MarkupDiscoverer>,
        ui: &'a mut UiController,
        damage: &'a mut PendingDamage,
        title: &'a mut PendingTitle,
        fetcher: &'a X,
        edits: &'a mut UndoManager<TextEdit>,
    ) -> Self {
        Self {
            browsing,
            ui,
            damage,
            title,
            fetcher,
            edits,
            clipboard: &NoClipboard,
        }
    }

    /// The clipboard copying and pasting go to; without it they do nothing.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: &'a dyn ClipboardAccess) -> Self {
        self.clipboard = clipboard;
        self
    }

    /// Hands the clipboard's answer to the chrome, which decides whether it
    /// still applies. A clipboard that failed changes nothing.
    pub fn answer(&mut self, reply: ClipboardReply) {
        let effects = match reply {
            ClipboardReply::Paste {
                ticket,
                outcome: Ok(text),
            } => self.ui.paste(ticket, &text),
            ClipboardReply::Cut {
                cut,
                outcome: Ok(()),
            } => self.ui.finish_cut(&cut),
            ClipboardReply::Paste {
                outcome: Err(error),
                ..
            } => {
                tracing::warn!(%error, "nothing was pasted");
                return;
            }
            ClipboardReply::Cut {
                outcome: Err(error),
                ..
            } => {
                tracing::warn!(%error, "nothing was cut");
                return;
            }
        };
        self.execute_ui(effects);
    }

    fn copy(&self, text: ClipboardText) {
        if let Err(error) = self.clipboard.copy(text) {
            tracing::warn!(%error, "nothing was copied");
        }
    }

    fn request_cut(&self, cut: CutRequest) {
        if let Err(error) = self.clipboard.request_cut(cut) {
            tracing::warn!(%error, "nothing was cut");
        }
    }

    /// Starts navigating to `url`; the document arrives later as a
    /// [`FetchResult`]. Supersedes every navigation and subresource fetch still
    /// in flight: their results are dropped by the browsing context.
    pub fn navigate(&mut self, url: Url) {
        let effects = self.browsing.navigate(url);
        self.execute_browser(effects);
    }

    /// Fetches the history entry shown.
    pub fn reload(&mut self) {
        let effects = self.browsing.reload();
        self.execute_browser(effects);
    }

    /// Applies a finished fetch to the browsing context.
    pub fn complete(&mut self, result: FetchResult) {
        let effects = self.browsing.complete(result);
        self.execute_browser(effects);
    }

    /// Carries out what the chrome asked for: a redraw is chrome damage, never
    /// a relayout of the document.
    pub fn execute_ui(&mut self, effects: UiEffects) {
        self.keep_history();
        for effect in effects {
            self.execute_ui_effect(effect);
        }
    }

    /// Moves what the chrome edited into the undo history.
    fn keep_history(&mut self) {
        let journal = self.ui.take_journal();
        if journal.ended() {
            self.edits.clear();
        }
        if let Some(edit) = journal.into_edit() {
            self.edits.record(edit);
        }
    }

    fn undo(&mut self) {
        if let Some(edit) = self.edits.undo() {
            let effects = self.ui.revert(&edit);
            self.execute_ui(effects);
        }
    }

    fn redo(&mut self) {
        if let Some(edit) = self.edits.redo() {
            let effects = self.ui.reapply(&edit);
            self.execute_ui(effects);
        }
    }

    fn execute_ui_effect(&mut self, effect: UiEffect) {
        match effect {
            UiEffect::None => {}
            UiEffect::ChromeDamaged => self.damage.record(Damage::Chrome),
            UiEffect::Navigate(url) => self.navigate(url),
            UiEffect::SubmitRejected(error) => {
                tracing::warn!(%error, "the address bar input was rejected");
                self.damage.record(Damage::Chrome);
            }
            UiEffect::RequestPaste(ticket) => self.clipboard.request_paste(ticket),
            UiEffect::Copy(text) => self.copy(text),
            UiEffect::Cut(cut) => self.request_cut(cut),
            UiEffect::Undo => self.undo(),
            UiEffect::Redo => self.redo(),
            UiEffect::ScrollBy { x, y } => {
                let effects = self.browsing.scroll_by(x, y);
                self.execute_browser(effects);
            }
            UiEffect::ScrollTo { axis, offset } => {
                let effects = self.browsing.scroll_to(axis, offset);
                self.execute_browser(effects);
            }
            UiEffect::ScrollToTop => {
                let effects = self.browsing.scroll_to_top();
                self.execute_browser(effects);
            }
            UiEffect::ScrollToBottom => {
                let effects = self.browsing.scroll_to_bottom();
                self.execute_browser(effects);
            }
            UiEffect::GoBack => {
                let effects = self.browsing.go_back();
                self.execute_browser(effects);
            }
            UiEffect::GoForward => {
                let effects = self.browsing.go_forward();
                self.execute_browser(effects);
            }
            UiEffect::Reload => self.reload(),
            UiEffect::Stop => {
                let effects = self.browsing.stop();
                self.execute_browser(effects);
            }
            UiEffect::FollowLink(region) => {
                let effects = self.browsing.follow_link(region);
                self.execute_browser(effects);
            }
        }
    }

    /// Carries out what the browsing context asked for: fetches go to the
    /// fetch executor, the omnibox follows the URL (chrome damage), document
    /// damage schedules a relayout, a new title waits for the loop to apply it.
    fn execute_browser(&mut self, effects: Effects) {
        for effect in effects {
            match effect {
                BrowserEffect::DocumentLoaded(_, url) => {
                    self.ui.show_loaded_url(&url);
                    self.damage.record(Damage::Chrome);
                }
                BrowserEffect::NavigationStarted(_, url)
                | BrowserEffect::AddressChanged(_, url) => {
                    self.ui.reset_to_url(&url);
                    self.damage.record(Damage::Chrome);
                }
                BrowserEffect::Fetch(request, navigation) => {
                    self.fetcher.execute(request, navigation);
                }
                BrowserEffect::FetchesSuperseded(current) => {
                    self.fetcher.discard_superseded(current);
                }
                BrowserEffect::ContentDamaged(_) => self.damage.record(Damage::Content),
                BrowserEffect::PageScrolled(_) => self.damage.record(Damage::Scroll),
                BrowserEffect::TitleChanged(_, title) => self.title.record(title),
            }
        }
        self.keep_history();
        self.show_navigation();
    }

    /// Tells the chrome's buttons what the page now allows.
    fn show_navigation(&mut self) {
        let effects = self.ui.set_navigation(navigation_of(self.browsing));
        for effect in effects {
            self.execute_ui_effect(effect);
        }
    }
}

fn navigation_of(browsing: &BrowsingContext<MarkupDiscoverer>) -> NavigationFacts {
    let mut facts = NavigationFacts::default();
    if browsing.can_go_back() {
        facts = facts.with_back();
    }
    if browsing.can_go_forward() {
        facts = facts.with_forward();
    }
    if browsing.can_reload() {
        facts = facts.with_reload();
    }
    if browsing.is_loading() {
        facts = facts.with_loading();
    }
    facts
}
