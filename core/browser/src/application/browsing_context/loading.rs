//! Whether a page is loading, and stopping it (#499).

use super::BrowsingContext;
use crate::domain::{BrowserEffect, Document, Effects, HistoryEntry};

impl<D> BrowsingContext<D> {
    /// Whether a page, or a sheet or image of the one shown, is still on its
    /// way.
    #[must_use]
    pub fn is_loading(&self) -> bool {
        self.pending.is_some() || self.document.as_ref().is_some_and(Document::is_loading)
    }

    /// Stops loading: the navigation in flight is cancelled with no history
    /// entry, and the page shown keeps only what arrived. Every late answer is
    /// dropped. Does nothing when nothing is loading.
    ///
    /// The address bar goes back to the page shown; before any page was shown
    /// it keeps the address asked for.
    pub fn stop(&mut self) -> Effects {
        if !self.is_loading() {
            return Effects::none();
        }
        let cancelled = self.pending.take().is_some();
        self.requested = None;
        self.navigations.supersede();
        self.installed = self.navigations.latest();
        let mut effects = Effects::from_iter([BrowserEffect::FetchesSuperseded(self.installed)]);
        self.stop_the_page(&mut effects);
        let shown = self.history.current().map(HistoryEntry::address);
        if let Some(address) = shown.filter(|_| cancelled) {
            effects.push(BrowserEffect::AddressChanged(self.id, address.clone()));
        }
        effects
    }

    fn stop_the_page(&mut self, effects: &mut Effects) {
        let Some(document) = self.document.as_mut().filter(|page| page.is_loading()) else {
            return;
        };
        document.stop_loading();
        effects.push(BrowserEffect::ContentDamaged(self.id));
    }
}
