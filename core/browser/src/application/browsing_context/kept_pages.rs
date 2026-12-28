//! Moving pages in and out of the page cache (#500).

use network::Url;

use super::BrowsingContext;
use super::completion::fetches_for;
use crate::domain::{
    BrowserEffect, Document, DocumentKey, DocumentTitle, Effects, HistoryEntry, Return,
    ScrollPosition,
};

impl<D> BrowsingContext<D> {
    /// The key of the document on screen.
    pub(super) fn shown_key(&self) -> Option<DocumentKey> {
        self.history.current().map(HistoryEntry::document)
    }

    /// Files the document just replaced, `left`, and drops what history or the
    /// limits no longer allow. Call once the new document is installed.
    pub(super) fn keep_left_page(&mut self, left: Option<DocumentKey>, replaced: Option<Document>) {
        let shown = self.shown_key();
        if let (Some(key), Some(mut document)) = (left, replaced)
            && Some(key) != shown
            && document.is_keepable()
        {
            document.discard_unkept();
            self.cache.keep(key, document, self.now);
        }
        if let Some(key) = shown {
            self.cache.remove(key);
        }
        self.forget_unreachable_pages();
    }

    pub(super) fn forget_unreachable_pages(&mut self) {
        self.cache.retain(&self.history.documents());
        self.cache.enforce(self.document.as_ref());
    }

    /// Shows the kept page of the entry at `index`, asking only for what it
    /// lacks. `None` when that page has to be fetched.
    pub(super) fn restore(&mut self, index: usize, address: &Url) -> Option<Effects> {
        let (mut document, position, title) = self.take_kept_page(index, address)?;
        self.pending = None;
        self.requested = None;
        self.navigations.supersede();
        let navigation = self.navigations.latest();
        self.remember_scroll();
        let left = self.shown_key();
        self.history.move_to(index);
        document.move_to(address.clone());
        let mut effects = Effects::from_iter([BrowserEffect::FetchesSuperseded(navigation)]);
        for fetch in fetches_for(document.request_missing(), navigation) {
            effects.push(fetch);
        }
        self.install(document, navigation, position, left);
        effects.push(BrowserEffect::AddressChanged(self.id, address.clone()));
        effects.push(BrowserEffect::TitleChanged(self.id, title));
        effects.push(self.content_damaged());
        Some(effects)
    }

    fn take_kept_page(
        &mut self,
        index: usize,
        address: &Url,
    ) -> Option<(Document, ScrollPosition, DocumentTitle)> {
        let entry = self.history.entry(index)?;
        let key = entry.document();
        let position = ScrollPosition::returning_to(entry.offset(), address.fragment().cloned());
        let title = entry
            .title()
            .cloned()
            .unwrap_or_else(|| DocumentTitle::from_url(address));
        let away = self.now.saturating_sub(self.cache.left_at(key)?);
        if self.policy.on_return(away) == Return::Fetch {
            self.cache.remove(key);
            return None;
        }
        Some((self.cache.take(key)?, position, title))
    }
}
