//! [`LayoutReport`] — what a finished layout tells the browsing context.

use crate::domain::link_target::LinkTargets;
use crate::domain::scroll::PageLayout;

/// The clickable links of a layout, and what scrolling needs to know about it.
#[derive(Clone, Debug, Default)]
pub struct LayoutReport {
    links: LinkTargets,
    page: PageLayout,
}

impl LayoutReport {
    #[must_use]
    pub const fn new(links: LinkTargets, page: PageLayout) -> Self {
        Self { links, page }
    }

    #[must_use]
    pub const fn page(&self) -> &PageLayout {
        &self.page
    }

    #[must_use]
    pub fn into_parts(self) -> (LinkTargets, PageLayout) {
        (self.links, self.page)
    }
}
