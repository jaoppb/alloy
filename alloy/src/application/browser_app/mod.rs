//! The state one browser session keeps between frames, and how it is entered
//! (`ADR-0019`).
//!
//! The document — and the rules for which fetch results may change it — live in
//! `core/browser`; the chrome lives in `core/ui`. This type holds both, hands
//! them to the [`EffectExecutor`] for each dispatch, and gives the loop the
//! handful of operations a pump cycle needs. Every field is private: `damage` →
//! [`BrowserApp::render`] → clean, and the context's link regions always
//! describing the content layer last rastered, are invariants only this type's
//! methods may move.

mod bar;
mod dispatch;
mod render;

#[cfg(test)]
mod bar_tests;
#[cfg(test)]
mod button_tests;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod clipboard_tests;
#[cfg(test)]
mod coalescing_tests;
#[cfg(test)]
mod damage_tests;
#[cfg(test)]
mod failure_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod keyboard_tests;
#[cfg(test)]
mod pointer_tests;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod scrollbar_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use browser::{BrowsingContext, FetchResult, MarkupDiscoverer, SessionHistory};
use graphics::{FontProvider, RenderBackend};
use history::UndoManager;
use network::Url;
use platform::{HostOs, HostPlatform};
use ui::{BarHighlight, ButtonHighlight, Keymap, TextEdit, Theme, UiController, UiRenderTree};
use window::{
    CursorIcon, InputText, KeyEvent, PhysicalPosition, Presenter, SurfaceSize, WindowTitle,
};

use self::render::ui_tree_for;
use crate::application::browser_services::BrowserServices;
use crate::application::button_press::ButtonPress;
use crate::application::clipboard_access::{ClipboardAccess, ClipboardReply, NoClipboard};
use crate::application::clock::Clock;
use crate::application::compositor::{Compositor, Damage, Layout, PendingDamage, Presented};
use crate::application::effects::EffectExecutor;
use crate::application::event_loop;
use crate::application::history_saving::HistorySaving;
use crate::application::keymap::resolve_keymap;
use crate::application::loop_stats::LoopStats;
use crate::application::pending_title::PendingTitle;
use crate::application::ports::{FetchExecutor, HistoryKeeper, IdlePause, KeymapSource};
use crate::application::wheel::Wheel;
use crate::error::AlloyError;

/// One browser session: browsing context, chrome, pending damage and the
/// compositor that turns them into frames.
pub struct BrowserApp<F, X, W, B> {
    services: BrowserServices<F, X, W>,
    browsing: BrowsingContext<MarkupDiscoverer>,
    pointer_position: Option<PhysicalPosition>,
    damage: PendingDamage,
    /// The title the next pump hands to the window (#84).
    title: PendingTitle,
    viewport: SurfaceSize,
    compositor: Compositor<B>,
    stats: LoopStats,
    /// A layout no presented frame has shown yet.
    unshown_layout: Option<Layout>,
    /// Focus, key routing and the omnibox.
    ui: UiController,
    /// Whose key rules and default bindings apply.
    host: HostOs,
    /// The one source of chrome geometry: the chrome is painted with it and
    /// `ui_tree` is laid out from it, so clicks land where pixels are drawn.
    theme: Theme,
    /// What can be undone, across the application.
    edits: UndoManager<TextEdit>,
    /// The pointer image the window was last asked for.
    cursor: CursorIcon,
    /// What the scrollbars were last drawn lit up with.
    highlight: BarHighlight,
    /// The same for the navigation buttons.
    button_highlight: ButtonHighlight,
    ui_tree: UiRenderTree,
    /// Boxed, unlike the other collaborators: it is used on a key press, never
    /// per frame, and most sessions in tests have none.
    clipboard: Box<dyn ClipboardAccess>,
    history_saving: HistorySaving,
}

impl<F, X, W, B> BrowserApp<F, X, W, B>
where
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    /// A session at `viewport` whose router resolves keys with `keymap`.
    pub fn new(
        viewport: SurfaceSize,
        services: BrowserServices<F, X, W>,
        compositor: Compositor<B>,
        keymap: Keymap,
    ) -> Self {
        let theme = Theme::DEFAULT;
        let host = HostPlatform::new().os();
        let ui_tree = ui_tree_for(viewport, &theme, []);
        let mut damage = PendingDamage::default();
        // The chrome has never been rastered: the first frame needs it.
        damage.record(Damage::Chrome);
        Self {
            services,
            browsing: BrowsingContext::new(MarkupDiscoverer),
            pointer_position: None,
            damage,
            title: PendingTitle::default(),
            viewport,
            compositor,
            stats: LoopStats::default(),
            unshown_layout: None,
            ui: UiController::new(keymap, host),
            host,
            theme,
            edits: UndoManager::default(),
            cursor: CursorIcon::Default,
            highlight: BarHighlight::default(),
            button_highlight: ButtonHighlight::default(),
            ui_tree,
            clipboard: Box::new(NoClipboard),
            history_saving: HistorySaving::default(),
        }
    }

    /// Starts from the `saved` history and hands every change of it to
    /// `keeper`.
    #[must_use]
    pub fn with_history(mut self, keeper: Box<dyn HistoryKeeper>, saved: SessionHistory) -> Self {
        self.browsing.restore_history(saved);
        self.history_saving = HistorySaving::new(keeper, &self.browsing);
        self
    }

    /// Copying and pasting go to `clipboard`; without it they do nothing.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: Box<dyn ClipboardAccess>) -> Self {
        self.clipboard = clipboard;
        self
    }

    /// Reads keys by the rules of `host` instead of the machine's; the
    /// bindings stay the ones given to [`Self::new`].
    #[must_use]
    pub const fn with_host(mut self, host: HostOs) -> Self {
        self.host = host;
        self.ui.set_host(host);
        self
    }

    /// Takes the time from `clock` instead of the one in the services.
    #[must_use]
    pub fn with_clock(mut self, clock: Box<dyn Clock>) -> Self {
        self.services.set_clock(clock);
        self
    }

    /// The next answer of the clipboard already waiting, if any.
    pub fn next_ready_clipboard_reply(&self) -> Option<ClipboardReply> {
        self.clipboard.next_reply()
    }

    /// Applies one answer of the clipboard.
    pub fn complete_clipboard_reply(&mut self, reply: ClipboardReply) {
        self.executor().answer(reply);
    }

    /// Navigates to `url`, then pumps until the window closes.
    ///
    /// `system` and `presenter` must already have a live window; see
    /// [`crate::composition::initial_window_attributes`].
    pub fn run<S, R>(
        &mut self,
        url: &Url,
        system: &mut S,
        presenter: &mut R,
    ) -> Result<LoopStats, AlloyError>
    where
        S: window::WindowSystem,
        R: Presenter,
    {
        self.run_until(url, system, presenter, |_| false)
    }

    /// [`Self::run`], but returns as soon as `should_stop` answers `true` for
    /// the accumulated [`LoopStats`] — a test waiting for specific background
    /// work without racing the fetch threads against a scripted close.
    pub fn run_until<S, R>(
        &mut self,
        url: &Url,
        system: &mut S,
        presenter: &mut R,
        should_stop: impl FnMut(&LoopStats) -> bool,
    ) -> Result<LoopStats, AlloyError>
    where
        S: window::WindowSystem,
        R: Presenter,
    {
        self.navigate(url.clone());
        self.serve(system, presenter, should_stop)
    }

    /// [`Self::run`], opening the entry of the restored history that was shown.
    pub fn resume<S, R>(
        &mut self,
        system: &mut S,
        presenter: &mut R,
    ) -> Result<LoopStats, AlloyError>
    where
        S: window::WindowSystem,
        R: Presenter,
    {
        self.executor().reload();
        self.serve(system, presenter, |_| false)
    }

    /// The loop, and the history's last save when it ends normally.
    fn serve<S, R>(
        &mut self,
        system: &mut S,
        presenter: &mut R,
        should_stop: impl FnMut(&LoopStats) -> bool,
    ) -> Result<LoopStats, AlloyError>
    where
        S: window::WindowSystem,
        R: Presenter,
    {
        let stats = event_loop::run_loop(system, presenter, self, should_stop)?;
        self.history_saving.close(&self.browsing);
        Ok(stats)
    }

    /// [`Self::run_until`], stopping as soon as the first frame has been laid
    /// out and presented.
    ///
    /// It does not return if the first page raster fails: the error card counts
    /// no relayout.
    pub fn run_until_first_frame<S, R>(
        &mut self,
        url: &Url,
        system: &mut S,
        presenter: &mut R,
    ) -> Result<LoopStats, AlloyError>
    where
        S: window::WindowSystem,
        R: Presenter,
    {
        self.run_until(url, system, presenter, |stats| stats.relayouts() >= 1)
    }

    /// What the loop has done so far.
    pub const fn stats(&self) -> LoopStats {
        self.stats.observing(self.browsing.stats())
    }

    /// Replaces the key bindings with what `source` supplies now (init or reload).
    pub fn reload_keymap(&mut self, source: &impl KeymapSource) {
        self.ui.set_keymap(resolve_keymap(source, self.host));
    }

    /// Starts navigating to `url`.
    pub fn navigate(&mut self, url: Url) {
        self.executor().navigate(url);
    }

    /// Routes a key event through the chrome and executes what it asks for.
    pub fn handle_key(&mut self, key: &KeyEvent) {
        let effects = self.ui.handle_key(&self.ui_tree, key);
        self.executor().execute_ui(effects);
    }

    /// Routes an input-method commit through the chrome.
    pub fn handle_text_committed(&mut self, text: InputText) {
        let effects = self.ui.handle_text_committed(text);
        self.executor().execute_ui(effects);
    }

    /// Runs what the keymap binds to a press of a mouse button.
    pub(crate) fn handle_button(&mut self, press: ButtonPress) {
        let effects = self
            .ui
            .handle_button(&self.ui_tree, press.button(), press.modifiers());
        self.executor().execute_ui(effects);
    }

    /// Scrolls the page for a wheel or touchpad movement.
    pub(crate) fn handle_wheel(&mut self, wheel: &Wheel) {
        let effects = self.ui.handle_scroll(
            &self.ui_tree,
            wheel.delta(),
            wheel.modifiers(),
            wheel.pointer(),
        );
        self.executor().execute_ui(effects);
    }

    /// The next finished fetch already waiting, if any.
    pub fn next_ready_fetch(&self) -> Option<FetchResult> {
        self.services.next_ready_fetch()
    }

    /// Applies one finished fetch.
    pub fn complete_fetch(&mut self, result: FetchResult) {
        self.executor().complete(result);
    }

    /// The title a loaded document asked for since the last call, if any; the
    /// loop gives it to `WindowSystem::set_title` (#84, ADR-0019).
    pub const fn take_title(&mut self) -> Option<WindowTitle> {
        self.title.take()
    }

    /// Where the pointer was last seen — `None` until it first enters.
    pub const fn pointer_position(&self) -> Option<PhysicalPosition> {
        self.pointer_position
    }

    pub const fn track_pointer(&mut self, position: Option<PhysicalPosition>) {
        self.pointer_position = position;
    }

    /// Adopts the new viewport; the next [`Self::render`] sizes both layers to it.
    ///
    /// A size the viewport already has is no damage, even after a failed frame
    /// (#437): the window system reports one right after the first frame.
    pub fn resize(&mut self, viewport: SurfaceSize) {
        if viewport == self.viewport {
            return;
        }
        self.viewport = viewport;
        self.rebuild_ui_tree();
        self.damage.record(Damage::Viewport);
    }

    /// Waits briefly after a pump cycle that found nothing to do.
    pub fn pause_idle(&self) {
        self.services.pause_idle();
    }

    /// Presents the last composed frame again, with no raster work. The first
    /// present of a layout makes it take effect and counts its relayout.
    pub fn repaint<R: Presenter>(&mut self, presenter: &mut R) -> Presented {
        let shown = self.compositor.repaint(presenter);
        self.commit_shown_layout(shown);
        shown
    }

    fn executor(&mut self) -> EffectExecutor<'_, X> {
        self.browsing.set_time(self.services.now());
        EffectExecutor::new(
            &mut self.browsing,
            &mut self.ui,
            &mut self.damage,
            &mut self.title,
            self.services.fetch_executor(),
            &mut self.edits,
        )
        .with_clipboard(&*self.clipboard)
    }
}
