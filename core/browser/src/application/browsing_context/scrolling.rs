//! The user's scrolling, and jumps to a section of the current document (#371).

use graphics::Au;
use network::{Fragment, Url};

use super::BrowsingContext;
use crate::domain::{BrowserEffect, Effects, PageLayout, ScrollOffset, ScrollPosition};

impl<D> BrowsingContext<D> {
    /// How far the current document is scrolled.
    #[must_use]
    pub const fn scroll_offset(&self) -> ScrollOffset {
        self.position.offset()
    }

    /// The offset and the section held, for a painter to settle against a new
    /// layout with [`ScrollPosition::settled`].
    #[must_use]
    pub const fn scroll_position(&self) -> &ScrollPosition {
        &self.position
    }

    /// Puts the offset back where the screen still shows the page, after a
    /// scroll that could not be drawn.
    pub fn restore_scroll(&mut self, offset: ScrollOffset) {
        self.position.restore(offset);
    }

    /// Scrolls by a distance, positive further right and down.
    pub fn scroll_by(&mut self, x: Au, y: Au) -> Effects {
        self.scroll(|position, page| position.move_by(x, y, page))
    }

    pub fn scroll_to_top(&mut self) -> Effects {
        self.scroll(ScrollPosition::move_to_top)
    }

    pub fn scroll_to_bottom(&mut self) -> Effects {
        self.scroll(ScrollPosition::move_to_bottom)
    }

    /// Whether `url` names a section of the document shown, so that going there
    /// needs no fetch.
    pub(super) fn names_a_section_here(&self, url: &Url) -> bool {
        let shown = self.document.as_ref().and_then(|document| document.url());
        url.fragment().is_some()
            && shown.is_some_and(|shown| shown.without_fragment() == url.without_fragment())
    }

    /// Jumps within the current document, abandoning any navigation still in
    /// flight (WHATWG HTML §7.4.2.3.3).
    pub(super) fn jump_to(&mut self, url: Url, section: Fragment) -> Effects {
        self.navigations.resume(self.installed);
        if let Some(document) = self.document.as_mut() {
            document.move_to(url.clone());
        }
        let mut effects = self.scroll(|position, page| {
            position.jump(section);
            position.settle(page);
        });
        effects.push(BrowserEffect::AddressChanged(self.id, url));
        effects
    }

    /// Applies `change` against the last layout; nothing moves without one. The
    /// page is reported scrolled only when what is drawn moves.
    fn scroll(&mut self, change: impl FnOnce(&mut ScrollPosition, &PageLayout)) -> Effects {
        let Some(page) = self.page.as_ref() else {
            return Effects::none();
        };
        let before = self.position.offset().snapped();
        change(&mut self.position, page);
        if self.position.offset().snapped() == before {
            return Effects::none();
        }
        Effects::from_iter([BrowserEffect::PageScrolled(self.id)])
    }
}
