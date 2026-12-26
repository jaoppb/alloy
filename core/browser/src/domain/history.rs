//! Session history: the pages a context has been to, and where it is (#372).
//!
//! Pure data. When an entry is added, replaced or returned to is the browsing
//! context's decision.

use std::collections::VecDeque;

use network::Url;

use crate::domain::{DocumentTitle, ScrollOffset};

/// How many entries are kept; the oldest is dropped past this.
pub const HISTORY_LIMIT: usize = 50;

/// Which loaded document an entry belongs to. Entries made by section jumps
/// share one, so moving between them needs no fetch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocumentKey(u64);

/// One page of the history. A kept page lives in the page cache under its
/// document key (#500), and the address, title and offset are what a saved
/// history (#501) holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    address: Url,
    title: Option<DocumentTitle>,
    offset: Option<ScrollOffset>,
    document: DocumentKey,
}

impl HistoryEntry {
    pub(crate) const fn new(
        address: Url,
        title: Option<DocumentTitle>,
        document: DocumentKey,
    ) -> Self {
        Self {
            address,
            title,
            offset: None,
            document,
        }
    }

    #[must_use]
    pub const fn address(&self) -> &Url {
        &self.address
    }

    /// The title the page had; `None` when it never loaded.
    #[must_use]
    pub const fn title(&self) -> Option<&DocumentTitle> {
        self.title.as_ref()
    }

    /// Where the page was scrolled when it was left; `None` when it was never
    /// left, or left before it could be scrolled.
    #[must_use]
    pub const fn offset(&self) -> Option<ScrollOffset> {
        self.offset
    }

    pub(crate) const fn document(&self) -> DocumentKey {
        self.document
    }

    pub(crate) const fn leave_at(&mut self, offset: Option<ScrollOffset>) {
        self.offset = offset;
    }

    /// Takes what a fresh load of this entry answered with. A different
    /// resource (a redirect) is `document`, no longer the one it shared, and
    /// the offset saved for the old one does not apply to it.
    pub(crate) fn reload_as(&mut self, address: Url, title: DocumentTitle, document: DocumentKey) {
        if self.address.without_fragment() != address.without_fragment() {
            self.document = document;
            self.offset = None;
        }
        self.address = address;
        self.title = Some(title);
    }
}

/// The entries in the order visited, and the one shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionHistory {
    entries: VecDeque<HistoryEntry>,
    current: usize,
    documents: u64,
}

impl SessionHistory {
    /// The entries, oldest first.
    #[must_use]
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &HistoryEntry> {
        self.entries.iter()
    }

    /// The place of the entry shown; `None` before any page landed.
    #[must_use]
    pub fn current_index(&self) -> Option<usize> {
        (!self.entries.is_empty()).then_some(self.current)
    }

    #[must_use]
    pub fn current(&self) -> Option<&HistoryEntry> {
        self.entries.get(self.current)
    }

    #[must_use]
    pub fn entry(&self, index: usize) -> Option<&HistoryEntry> {
        self.entries.get(index)
    }

    /// The documents some entry still belongs to.
    pub(crate) fn documents(&self) -> Vec<DocumentKey> {
        self.entries.iter().map(HistoryEntry::document).collect()
    }

    pub(crate) fn current_mut(&mut self) -> Option<&mut HistoryEntry> {
        self.entries.get_mut(self.current)
    }

    /// A key no document has had.
    pub(crate) const fn new_document(&mut self) -> DocumentKey {
        self.documents = self.documents.wrapping_add(1);
        DocumentKey(self.documents)
    }

    /// Adds `entry` after the one shown, dropping every entry ahead of it.
    pub(crate) fn push(&mut self, entry: HistoryEntry) {
        self.entries.truncate(self.current.saturating_add(1));
        self.entries.push_back(entry);
        if self.entries.len() > HISTORY_LIMIT {
            self.entries.pop_front();
        }
        self.current = self.entries.len().saturating_sub(1);
    }

    /// Puts `entry` in the place of the one shown; entries ahead stay.
    pub(crate) fn replace(&mut self, entry: HistoryEntry) {
        let Some(shown) = self.current_mut() else {
            return self.push(entry);
        };
        *shown = entry;
    }

    /// Shows the entry at `index`; an index past the end changes nothing.
    pub(crate) fn move_to(&mut self, index: usize) {
        if index < self.entries.len() {
            self.current = index;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use network::Url;

    use super::{HISTORY_LIMIT, HistoryEntry, SessionHistory};

    fn url(path: &str) -> Url {
        Url::parse(&format!("http://example.com/{path}")).unwrap()
    }

    fn visit(history: &mut SessionHistory, path: &str) {
        let document = history.new_document();
        history.push(HistoryEntry::new(url(path), None, document));
    }

    fn visited(history: &SessionHistory) -> Vec<Url> {
        history
            .entries()
            .map(|entry| entry.address().clone())
            .collect()
    }

    #[test]
    fn an_empty_history_shows_nothing() {
        let history = SessionHistory::default();

        assert_eq!(history.current_index(), None);
        assert!(history.current().is_none());
    }

    #[test]
    fn a_push_after_going_back_drops_the_entries_ahead() {
        let mut history = SessionHistory::default();
        visit(&mut history, "a");
        visit(&mut history, "b");
        visit(&mut history, "c");
        history.move_to(0);

        visit(&mut history, "d");

        assert_eq!(visited(&history), [url("a"), url("d")]);
        assert_eq!(history.current_index(), Some(1));
    }

    #[test]
    fn a_replace_keeps_the_entries_ahead() {
        let mut history = SessionHistory::default();
        visit(&mut history, "a");
        visit(&mut history, "b");
        history.move_to(0);
        let document = history.new_document();

        history.replace(HistoryEntry::new(url("z"), None, document));

        assert_eq!(visited(&history), [url("z"), url("b")]);
    }

    #[test]
    fn the_oldest_entry_is_dropped_past_the_limit() {
        let mut history = SessionHistory::default();
        for number in 0..=HISTORY_LIMIT {
            visit(&mut history, &number.to_string());
        }

        assert_eq!(history.entries().len(), HISTORY_LIMIT);
        assert_eq!(history.entry(0).unwrap().address(), &url("1"));
        assert_eq!(history.current_index(), Some(HISTORY_LIMIT - 1));
    }

    #[test]
    fn a_move_past_the_end_changes_nothing() {
        let mut history = SessionHistory::default();
        visit(&mut history, "a");

        history.move_to(1);

        assert_eq!(history.current_index(), Some(0));
    }
}
