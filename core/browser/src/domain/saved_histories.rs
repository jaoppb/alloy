//! The histories kept across restarts (#501): one per tab to come (#546), and
//! which one is active. Today exactly one is shown; the others are carried.

use crate::domain::SessionHistory;

/// How many histories a saved file may hold.
pub const SAVED_HISTORIES_LIMIT: usize = 16;

/// At least one history, at most [`SAVED_HISTORIES_LIMIT`], one of them active.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedHistories {
    histories: Vec<SessionHistory>,
    active: usize,
}

impl Default for SavedHistories {
    fn default() -> Self {
        Self {
            histories: vec![SessionHistory::default()],
            active: 0,
        }
    }
}

impl SavedHistories {
    /// `None` unless there is a history at `active` and no more than the limit.
    #[must_use]
    pub fn new(histories: Vec<SessionHistory>, active: usize) -> Option<Self> {
        let fits = active < histories.len() && histories.len() <= SAVED_HISTORIES_LIMIT;
        fits.then_some(Self { histories, active })
    }

    /// The histories, in the order kept.
    #[must_use]
    pub fn histories(&self) -> impl ExactSizeIterator<Item = &SessionHistory> {
        self.histories.iter()
    }

    #[must_use]
    pub const fn active_index(&self) -> usize {
        self.active
    }

    #[must_use]
    pub fn active(&self) -> Option<&SessionHistory> {
        self.histories.get(self.active)
    }

    /// Puts `history` in the place of the active one; the others stay.
    pub fn replace_active(&mut self, history: SessionHistory) {
        if let Some(active) = self.histories.get_mut(self.active) {
            *active = history;
        }
    }
}
