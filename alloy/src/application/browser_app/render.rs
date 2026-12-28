//! Turning pending damage into a presented frame.

use graphics::{FontProvider, Point, RenderBackend};
use region::ContentRegion;
use ui::{Theme, UiRenderTree};
use window::{Presenter, SurfaceSize};

use super::BrowserApp;
use crate::application::compositor::{
    ChromeScene, ContentScene, Layout, PendingDamage, Presented, Rendered, Scene,
};
use crate::application::ports::{FetchExecutor, IdlePause};
use crate::error::AlloyError;

impl<F, X, W, B> BrowserApp<F, X, W, B>
where
    F: FontProvider + 'static,
    X: FetchExecutor,
    W: IdlePause,
    B: RenderBackend,
{
    /// Rasters whatever the accumulated damage invalidated, composes the
    /// layers and presents once.
    ///
    /// Chrome damage re-rasters the chrome strip only. Content damage is the
    /// relayout. A layout takes effect, its links clickable and its relayout
    /// counted, only once a frame showing it was actually presented (the I4
    /// coalescing proof and `run_until_first_frame` rest on the count). With no
    /// document yet there is nothing to lay out, and that damage is dropped.
    ///
    /// A failed frame never ends the session (#236). The damage is consumed
    /// either way: a failed raster is tried again by later damage (see
    /// [`Compositor::render`](crate::Compositor::render)), and a failed present
    /// by [`Self::repaint`].
    pub fn render<R: Presenter>(&mut self, presenter: &mut R) -> Presented {
        // Every change of the history damages something, so this sees them all.
        self.history_saving.keep_changes(&self.browsing);
        let damage = self.damage.take();
        if damage.needs_chrome() {
            self.reveal_caret();
        }
        let rendered = match self.render_damage(damage, presenter) {
            Ok(rendered) => rendered,
            Err(error) => {
                tracing::error!(%error, "the frame could not be rendered");
                return Presented::NotYet;
            }
        };
        let shown = rendered.presented();
        if let Some(offset) = rendered.unscrolled() {
            self.browsing.restore_scroll(offset);
        }
        self.hold_layout(rendered.into_layout());
        self.commit_shown_layout(shown);
        shown
    }

    fn render_damage<R: Presenter>(
        &mut self,
        damage: PendingDamage,
        presenter: &mut R,
    ) -> Result<Rendered, AlloyError> {
        let scene = Scene::new(
            ChromeScene::new(
                self.ui.omnibox().state(),
                self.theme.omnibox(),
                self.ui_tree.chrome_size()?,
            )
            .with_navigation(self.ui.navigation(), self.button_highlight),
            ContentScene::new(
                self.browsing.document(),
                self.ui_tree.content_size()?,
                self.browsing.scroll_position(),
            )
            .with_scrollbars(self.theme.scrollbar, self.highlight),
            self.services.font_provider(),
            self.viewport,
        );
        Ok(self.compositor.render(damage, &scene, presenter))
    }

    /// Keeps a rastered layout until a frame shows it, replacing one that
    /// never reached the screen.
    fn hold_layout(&mut self, layout: Layout) {
        if !matches!(layout, Layout::Untouched) {
            self.unshown_layout = Some(layout);
        }
    }

    /// Adopts the held layout once its frame is on screen, so the link regions
    /// and the UI tree hit-testing them never describe a page the user cannot
    /// see. A failed present can put that off to a later frame.
    pub(super) fn commit_shown_layout(&mut self, shown: Presented) {
        if !shown.is_shown() {
            return;
        }
        match self.unshown_layout.take() {
            None | Some(Layout::Untouched) => {}
            Some(Layout::NoRows | Layout::Failed) => {
                self.browsing.layout_failed();
                self.rebuild_ui_tree();
            }
            Some(Layout::Done(report)) => {
                self.stats.record_relayout();
                self.browsing.layout_completed(report);
                self.rebuild_ui_tree();
            }
        }
        // Only now: a click must hit what is on screen.
        let scroll = self.compositor.content_scroll();
        self.ui_tree.set_scroll(Point::new(scroll.x(), scroll.y()));
        let bars = self.compositor.content_bars();
        self.ui_tree.set_scrollbars(bars, self.theme.scrollbar);
    }

    pub(super) fn rebuild_ui_tree(&mut self) {
        let scroll = self.ui_tree.scroll();
        let bars = self.ui_tree.content_scroll();
        self.ui_tree = ui_tree_for(self.viewport, &self.theme, self.browsing.content_regions());
        self.ui_tree.set_scroll(scroll);
        self.ui_tree.set_scrollbars(bars, self.theme.scrollbar);
    }
}

/// The UI tree for `viewport`, or the inert fallback when the viewport cannot
/// hold the chrome; the compositor then shows the chrome alone (#118).
pub(super) fn ui_tree_for(
    viewport: SurfaceSize,
    theme: &Theme,
    regions: impl IntoIterator<Item = ContentRegion>,
) -> UiRenderTree {
    UiRenderTree::build(viewport, theme.omnibox(), regions)
        .unwrap_or_else(|_| UiRenderTree::fallback(viewport, theme.omnibox()))
}
