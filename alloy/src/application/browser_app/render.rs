//! Turning pending damage into a presented frame.

use browser::LinkTargets;
use graphics::{FontProvider, RenderBackend};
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
    /// relayout — the only path that counts a relayout, and only once a frame
    /// laid out from a document was actually presented (the I4 coalescing proof
    /// and `run_until_first_frame` both rest on that). With no document yet
    /// there is nothing to lay out, and that damage is dropped.
    ///
    /// A failed frame never ends the session (#236). The damage is consumed
    /// either way: a failed raster is tried again by the next new damage, and a
    /// failed present by [`Self::repaint`].
    pub fn render<R: Presenter>(&mut self, presenter: &mut R) -> Presented {
        let damage = self.damage.take();
        let rendered = match self.render_damage(damage, presenter) {
            Ok(rendered) => rendered,
            Err(error) => {
                tracing::error!(%error, "the frame could not be rendered");
                return Presented::NotYet;
            }
        };
        let shown = rendered.presented();
        self.commit_layout(rendered.into_layout());
        self.count_relayout(shown);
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
            ),
            ContentScene::new(self.browsing.document(), self.ui_tree.content_size()?),
            self.services.font_provider(),
            self.viewport,
        );
        Ok(self.compositor.render(damage, &scene, presenter))
    }

    /// Adopts a rastered layout in one step, so the link regions and the UI
    /// tree hit-testing them never describe a different layout than the
    /// content layer.
    fn commit_layout(&mut self, layout: Layout) {
        let links = match layout {
            Layout::Untouched => return,
            Layout::NoRows | Layout::Failed => {
                self.unshown_relayout = false;
                LinkTargets::default()
            }
            Layout::Done(links) => {
                self.unshown_relayout = true;
                links
            }
        };
        self.browsing.layout_completed(links);
        self.ui_tree = ui_tree_for(self.viewport, &self.theme, self.browsing.content_regions());
    }

    /// Counts the laid-out frame the first time it reaches the screen, which a
    /// failed present can put off to a later one.
    pub(super) fn count_relayout(&mut self, shown: Presented) {
        if shown.is_shown() && std::mem::take(&mut self.unshown_relayout) {
            self.stats.record_relayout();
        }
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
