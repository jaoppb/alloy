//! When the session history is handed to whoever keeps it (#501).

use browser::{BrowsingContext, MarkupDiscoverer, SessionHistory};

use crate::application::ports::HistoryKeeper;

/// The keeper, and the history it was last given.
///
/// A change is an entry added, replaced, left or returned to; scrolling the
/// page on screen is not one, and reaches the keeper with the next change or
/// when the session ends.
#[derive(Default)]
pub struct HistorySaving {
    keeper: Option<Box<dyn HistoryKeeper>>,
    seen: SessionHistory,
}

impl HistorySaving {
    /// Keeps `browsing`'s history from now on; what it holds now is saved
    /// already.
    pub fn new(
        keeper: Box<dyn HistoryKeeper>,
        browsing: &BrowsingContext<MarkupDiscoverer>,
    ) -> Self {
        Self {
            keeper: Some(keeper),
            seen: browsing.history().clone(),
        }
    }

    pub fn keep_changes(&mut self, browsing: &BrowsingContext<MarkupDiscoverer>) {
        let Some(keeper) = self.keeper.as_ref() else {
            return;
        };
        if *browsing.history() == self.seen {
            return;
        }
        self.seen = browsing.history().clone();
        keeper.keep(browsing.history_snapshot());
    }

    /// Saves where the session ended.
    pub fn close(&mut self, browsing: &BrowsingContext<MarkupDiscoverer>) {
        if let Some(keeper) = self.keeper.take() {
            keeper.close(browsing.history_snapshot());
        }
    }
}
