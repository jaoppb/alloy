//! Back, forward and reload, and when a navigation enters the history
//! (#372, #373).
//!
//! A navigation that fetches changes the history only when its page lands;
//! until then it is pending, and a superseded one leaves no trace.

use network::Url;

use super::BrowsingContext;
use super::completion::fetches_for;
use crate::domain::{
    BrowserEffect, Document, DocumentRequest, DocumentTitle, Effects, FetchRequest, HistoryEntry,
    ScrollPosition, SessionHistory,
};

/// What landing the pending navigation does to the history.
#[derive(Clone, Copy, Debug)]
pub(super) enum Commit {
    Push,
    Replace,
    /// Return to the entry at this index; a reload returns to the one shown.
    Traverse(usize),
}

#[derive(Clone, Copy)]
enum Direction {
    Back,
    Forward,
}

impl<D> BrowsingContext<D> {
    /// The pages visited.
    #[must_use]
    pub const fn history(&self) -> &SessionHistory {
        &self.history
    }

    /// The history as it is to be saved: the entry on screen takes the offset
    /// the page is at now.
    #[must_use]
    pub fn history_snapshot(&self) -> SessionHistory {
        let mut history = self.history.clone();
        if self.shown_url().is_none() {
            return history;
        }
        if let Some(entry) = history.current_mut() {
            entry.leave_at(self.position.kept(self.page.is_some()));
        }
        history
    }

    /// Takes a saved history, before any page was asked for; a context that
    /// has been anywhere keeps its own. [`Self::reload`] then loads the entry
    /// that was shown.
    pub fn restore_history(&mut self, history: SessionHistory) {
        if self.history.current_index().is_none() && self.pending.is_none() {
            self.history = history;
        }
    }

    /// Goes to the entry before the one shown, or before the one still
    /// loading. Does nothing when there is none.
    pub fn go_back(&mut self) -> Effects {
        self.go(Direction::Back)
    }

    /// Goes to the entry after. Does nothing when there is none.
    pub fn go_forward(&mut self) -> Effects {
        self.go(Direction::Forward)
    }

    /// Fetches the page shown again, superseding what was in flight. No entry
    /// is added and the page comes back at its scroll offset. Does nothing
    /// while there is no entry, so a first load still in flight is left alone.
    pub fn reload(&mut self) -> Effects {
        let Some(shown) = self.history.current_index() else {
            return Effects::none();
        };
        let Some(address) = self.address_of(shown) else {
            return Effects::none();
        };
        self.fetch_document(address, Commit::Traverse(shown))
    }

    /// Fetches `url`, superseding what was in flight; `commit` is applied when
    /// it lands.
    pub(super) fn fetch_document(&mut self, url: Url, commit: Commit) -> Effects {
        self.navigations.supersede();
        self.pending = Some(commit);
        self.requested = Some(url.clone());
        let navigation = self.navigations.latest();
        Effects::from_iter([
            BrowserEffect::NavigationStarted(self.id, url.clone()),
            BrowserEffect::Fetch(
                FetchRequest::Document(DocumentRequest::get(url)),
                navigation,
            ),
        ])
    }

    /// How a navigation to `url` enters the history: the address already shown
    /// is replaced, anything else is a new entry.
    pub(super) fn commit_for(&self, url: &Url) -> Commit {
        match self.history.current() {
            Some(entry) if entry.address() == url => Commit::Replace,
            _ => Commit::Push,
        }
    }

    /// Gives up the navigation in flight; the document shown is current again.
    ///
    /// What that page still awaited is asked for again: the answers that came
    /// meanwhile were dropped, and the queued fetches discarded.
    pub(super) fn abandon_pending(&mut self) -> Effects {
        self.requested = None;
        let outstanding = self
            .pending
            .take()
            .and_then(|_| self.document.as_ref().map(Document::outstanding));
        self.navigations.resume(self.installed);
        let Some(outstanding) = outstanding.filter(|found| found.iter().next().is_some()) else {
            return Effects::none();
        };
        self.navigations.supersede();
        self.installed = self.navigations.latest();
        fetches_for(outstanding, self.installed)
    }

    /// Writes down where the page being left is scrolled to. A generated page
    /// (the error card) keeps what its entry held.
    pub(super) fn remember_scroll(&mut self) {
        if self.shown_url().is_none() {
            return;
        }
        let offset = self.position.kept(self.page.is_some());
        if let Some(entry) = self.history.current_mut() {
            entry.leave_at(offset);
        }
    }

    /// Records the page that just loaded from `address`, and says where it is
    /// to be scrolled.
    pub(super) fn commit_loaded(&mut self, address: &Url, title: &DocumentTitle) -> ScrollPosition {
        self.remember_scroll();
        self.requested = None;
        let document = self.history.new_document();
        let entry = HistoryEntry::new(address.clone(), Some(title.clone()), document);
        let section = address.fragment().cloned();
        match self.pending.take().unwrap_or(Commit::Push) {
            Commit::Push => self.history.push(entry),
            Commit::Replace => self.history.replace(entry),
            Commit::Traverse(index) => {
                return self.return_to(index, address, title);
            }
        }
        ScrollPosition::at_top(section)
    }

    /// Records that the pending navigation failed: the entry is the address
    /// asked for, and one returned to keeps what it held.
    pub(super) fn commit_failed(&mut self) {
        self.remember_scroll();
        let requested = self.requested.take();
        let commit = self.pending.take();
        if let Some(Commit::Traverse(index)) = commit {
            return self.history.move_to(index);
        }
        let Some(address) = requested else {
            return;
        };
        let document = self.history.new_document();
        let entry = HistoryEntry::new(address, None, document);
        match commit {
            Some(Commit::Replace) => self.history.replace(entry),
            _ => self.history.push(entry),
        }
    }

    fn return_to(&mut self, index: usize, address: &Url, title: &DocumentTitle) -> ScrollPosition {
        self.history.move_to(index);
        let document = self.history.new_document();
        let Some(entry) = self.history.current_mut() else {
            return ScrollPosition::default();
        };
        entry.reload_as(address.clone(), title.clone(), document);
        ScrollPosition::returning_to(entry.offset(), address.fragment().cloned())
    }

    fn go(&mut self, direction: Direction) -> Effects {
        let Some(target) = self.neighbour(direction) else {
            return Effects::none();
        };
        let Some(address) = self.address_of(target) else {
            return Effects::none();
        };
        // A restored entry is current before anything is on screen.
        if self.history.current_index() == Some(target) && self.document.is_some() {
            return self.stay(address);
        }
        if self.shares_the_document(target) {
            return self.traverse_within(target, address);
        }
        if let Some(effects) = self.restore(target, &address) {
            return effects;
        }
        self.fetch_document(address, Commit::Traverse(target))
    }

    /// Whether [`Self::go_back`] would do anything.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.neighbour(Direction::Back).is_some()
    }

    /// Whether [`Self::go_forward`] would do anything.
    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        self.neighbour(Direction::Forward).is_some()
    }

    /// Whether [`Self::reload`] would do anything.
    #[must_use]
    pub fn can_reload(&self) -> bool {
        self.history.current_index().is_some()
    }

    /// The index one step from where the context is heading.
    fn neighbour(&self, direction: Direction) -> Option<usize> {
        let current = self.history.current_index()?;
        let heading = match self.pending {
            Some(Commit::Push) => {
                return matches!(direction, Direction::Back).then_some(current);
            }
            Some(Commit::Traverse(index)) => index,
            Some(Commit::Replace) | None => current,
        };
        let next = match direction {
            Direction::Back => heading.checked_sub(1)?,
            Direction::Forward => heading.saturating_add(1),
        };
        self.history.entry(next).map(|_| next)
    }

    fn address_of(&self, index: usize) -> Option<Url> {
        self.history
            .entry(index)
            .map(|entry| entry.address().clone())
    }

    /// Cancels the load: the entry asked for is the one still shown.
    fn stay(&mut self, address: Url) -> Effects {
        let mut effects = self.abandon_pending();
        effects.push(BrowserEffect::AddressChanged(self.id, address));
        effects
    }

    /// Whether the entry at `index` is a place in the document on screen.
    fn shares_the_document(&self, index: usize) -> bool {
        let shown = self.history.current().map(HistoryEntry::document);
        let wanted = self.history.entry(index).map(HistoryEntry::document);
        self.shown_url().is_some() && shown == wanted
    }

    fn traverse_within(&mut self, index: usize, address: Url) -> Effects {
        let mut effects = self.abandon_pending();
        self.remember_scroll();
        self.history.move_to(index);
        let offset = self.history.current().and_then(HistoryEntry::offset);
        if let Some(document) = self.document.as_mut() {
            document.move_to(address.clone());
        }
        let position = ScrollPosition::returning_to(offset, address.fragment().cloned());
        effects.extend(self.reposition(position));
        effects.push(BrowserEffect::AddressChanged(self.id, address));
        effects
    }
}
