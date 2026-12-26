//! The user's scrolling, and jumps to a section of the current document (#371).

use graphics::Au;
use network::{Fragment, Url};
use region::ScrollAxis;

use super::BrowsingContext;
use crate::domain::{
    BrowserEffect, Document, Effects, HistoryEntry, PageLayout, ScrollOffset, ScrollPosition,
};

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

    /// Puts one axis at `offset`, as a scrollbar does.
    pub fn scroll_to(&mut self, axis: ScrollAxis, offset: Au) -> Effects {
        self.scroll(|position, page| position.move_along(axis, offset, page))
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
        url.fragment().is_some()
            && self
                .shown_url()
                .is_some_and(|shown| shown.without_fragment() == url.without_fragment())
    }

    /// The address of the document shown; a generated page has none.
    pub(super) fn shown_url(&self) -> Option<&Url> {
        self.document.as_ref().and_then(Document::url)
    }

    /// Jumps within the current document, abandoning any navigation still in
    /// flight (WHATWG HTML §7.4.2.3.3). Another section is a new history entry
    /// of the same document.
    pub(super) fn jump_to(&mut self, url: Url, section: Fragment) -> Effects {
        let mut effects = self.abandon_pending();
        self.remember_scroll();
        self.add_section_entry(&url);
        self.forget_unreachable_pages();
        if let Some(document) = self.document.as_mut() {
            document.move_to(url.clone());
        }
        let mut position = self.position.clone();
        position.jump(section);
        effects.extend(self.reposition(position));
        effects.push(BrowserEffect::AddressChanged(self.id, url));
        effects
    }

    /// Takes a new `position`, settled against the page if it has a layout;
    /// without one the next layout settles it.
    pub(super) fn reposition(&mut self, position: ScrollPosition) -> Effects {
        let before = self.position.offset().snapped();
        self.position = position;
        if let Some(page) = self.page.as_ref() {
            self.position.settle(page);
        }
        self.report_movement(before)
    }

    fn add_section_entry(&mut self, url: &Url) {
        let Some(shown) = self.history.current() else {
            return;
        };
        if shown.address() == url {
            return;
        }
        let entry = HistoryEntry::new(url.clone(), shown.title().cloned(), shown.document());
        self.history.push(entry);
    }

    fn report_movement(&self, before: ScrollOffset) -> Effects {
        if self.page.is_none() || self.position.offset().snapped() == before {
            return Effects::none();
        }
        Effects::from_iter([BrowserEffect::PageScrolled(self.id)])
    }

    /// Applies `change` against the last layout; nothing moves without one. The
    /// page is reported scrolled only when what is drawn moves.
    fn scroll(&mut self, change: impl FnOnce(&mut ScrollPosition, &PageLayout)) -> Effects {
        let Some(page) = self.page.as_ref() else {
            return Effects::none();
        };
        let before = self.position.offset().snapped();
        change(&mut self.position, page);
        self.report_movement(before)
    }
}
