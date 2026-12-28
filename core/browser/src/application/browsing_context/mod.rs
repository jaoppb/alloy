//! The browsing context: the document a window shows, as a pure state machine.
//!
//! Commands go in ([`BrowsingContext::navigate`], [`BrowsingContext::follow_link`],
//! [`BrowsingContext::complete`], [`BrowsingContext::layout_completed`]) and
//! [`BrowserEffect`]s come out. The context never spawns, sleeps or fetches
//! (#110 decision 4) — which is what lets every supersession rule below be
//! proved with plain function calls.
//!
//! [`BrowsingContext::complete`] and its helpers live in [`completion`]; back,
//! forward and the history in [`history`].

use std::time::Duration;

use network::Url;
use region::{ContentRegion, ContextId, LayoutEpoch, RegionId};

use crate::application::SubresourceDiscoverer;
use crate::domain::{
    BrowserEffect, CachePolicy, ContentRegions, ContextStats, DefaultCachePolicy, Document,
    DocumentKey, Effects, LayoutReport, LinkTargets, NavigationId, Navigations, PageCache,
    PageLayout, ScrollPosition, SessionHistory, resolve_link,
};

mod completion;
mod history;
#[cfg(test)]
mod history_tests;
mod kept_pages;
#[cfg(test)]
mod kept_pages_tests;
mod loading;
#[cfg(test)]
mod loading_tests;
mod scrolling;
#[cfg(test)]
mod scrolling_tests;
#[cfg(test)]
mod tests;

use history::Commit;

/// One browsing context — today always the root one (#110 decision 14).
pub struct BrowsingContext<D> {
    id: ContextId,
    navigations: Navigations,
    document: Option<Document>,
    /// The navigation that installed `document`.
    installed: NavigationId,
    history: SessionHistory,
    /// What landing the navigation in flight does to the history.
    pending: Option<Commit>,
    /// The address that navigation asked for.
    requested: Option<Url>,
    position: ScrollPosition,
    /// The last layout of `document` that reached the screen.
    page: Option<PageLayout>,
    regions: ContentRegions,
    discoverer: D,
    /// The pages left, for back and forward (#500).
    cache: PageCache,
    policy: Box<dyn CachePolicy>,
    /// The time the owner last told; this crate has no clock.
    now: Duration,
    stats: ContextStats,
}

impl<D: SubresourceDiscoverer> BrowsingContext<D> {
    /// The root context, showing nothing yet, finding subresources with `discoverer`.
    #[must_use]
    pub fn new(discoverer: D) -> Self {
        let id = ContextId::ROOT;
        let navigations = Navigations::new(id);
        Self {
            id,
            installed: navigations.latest(),
            navigations,
            history: SessionHistory::default(),
            pending: None,
            requested: None,
            document: None,
            position: ScrollPosition::default(),
            page: None,
            regions: ContentRegions::new(id),
            discoverer,
            cache: PageCache::default(),
            policy: Box::new(DefaultCachePolicy),
            now: Duration::ZERO,
            stats: ContextStats::default(),
        }
    }

    /// Replaces the rules of the page cache.
    #[must_use]
    pub fn with_cache_policy(mut self, policy: impl CachePolicy + 'static) -> Self {
        self.policy = Box::new(policy);
        self
    }

    /// Takes the time, counted from any fixed origin, that the commands which
    /// follow happen at.
    pub const fn set_time(&mut self, now: Duration) {
        self.now = now;
    }

    /// Starts navigating to `url`, superseding every navigation and subresource
    /// fetch still in flight: their results will arrive stamped with an id that
    /// is no longer the latest and be dropped.
    ///
    /// A `url` naming a section of the document shown is jumped to instead,
    /// with no fetch.
    pub fn navigate(&mut self, url: Url) -> Effects {
        if let Some(section) = url.fragment().cloned()
            && self.names_a_section_here(&url)
        {
            return self.jump_to(url, section);
        }
        let commit = self.commit_for(&url);
        self.fetch_document(url, commit)
    }

    /// Follows the link `region` stands for. A region from an earlier layout is
    /// logged and ignored — never resolved against whatever now sits at its index.
    pub fn follow_link(&mut self, region: RegionId) -> Effects {
        let Some(target) = self.link_destination(region) else {
            return Effects::none();
        };
        tracing::info!(url = %target, "link clicked, navigating");
        self.navigate(target)
    }

    /// Takes a finished layout that is now on screen: mints the [`RegionId`]s
    /// ([`BrowsingContext::content_regions`]) `core/ui` hit-tests, under a new
    /// epoch, and settles the scroll offset against it.
    pub fn layout_completed(&mut self, report: LayoutReport) -> LayoutEpoch {
        let (links, page) = report.into_parts();
        self.position.settle(&page);
        self.page = Some(page);
        self.replace_regions(links)
    }

    /// The page on screen could not be laid out: it has no links and does not
    /// scroll. The offset is kept for the next layout.
    pub fn layout_failed(&mut self) -> LayoutEpoch {
        self.page = None;
        self.replace_regions(LinkTargets::default())
    }

    fn replace_regions(&mut self, links: LinkTargets) -> LayoutEpoch {
        self.regions.replace(links);
        self.regions.epoch()
    }
}

impl<D> BrowsingContext<D> {
    /// A new document starts from no sheets, images or link regions, and any
    /// region id minted for the old one stops resolving. The page it takes the
    /// place of, `left`, goes to the page cache.
    fn install(
        &mut self,
        document: Document,
        navigation: NavigationId,
        position: ScrollPosition,
        left: Option<DocumentKey>,
    ) {
        self.regions.invalidate();
        self.installed = navigation;
        self.position = position;
        self.page = None;
        let replaced = self.document.replace(document);
        self.keep_left_page(left, replaced);
    }

    const fn content_damaged(&self) -> BrowserEffect {
        BrowserEffect::ContentDamaged(self.id)
    }

    /// The link regions of the last layout, in paint order.
    pub fn content_regions(&self) -> impl Iterator<Item = ContentRegion> + '_ {
        self.regions.iter()
    }

    /// The context's id.
    #[must_use]
    pub const fn id(&self) -> ContextId {
        self.id
    }

    /// The document shown now, if any navigation has completed.
    #[must_use]
    pub const fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    /// The latest navigation; results stamped with any other id are dropped.
    #[must_use]
    pub const fn current_navigation(&self) -> NavigationId {
        self.navigations.latest()
    }

    /// What the context has accepted so far.
    #[must_use]
    pub const fn stats(&self) -> ContextStats {
        self.stats
    }

    fn link_destination(&self, region: RegionId) -> Option<Url> {
        let href = self
            .regions
            .href(region)
            .inspect_err(|error| tracing::warn!(%error, "ignoring a click on a stale link region"))
            .ok()?;
        let document = self.document.as_ref()?;
        resolve_link(document.url()?, document.base_url()?, href)
            .inspect_err(|error| tracing::warn!(href, %error, "failed to resolve link target"))
            .ok()
    }
}
