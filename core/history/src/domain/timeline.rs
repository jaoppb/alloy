//! [`Timeline`] — entries in the order they happened, and the one shown.

use std::collections::VecDeque;

/// At most `LIMIT` entries; the oldest is dropped past that. Adding one after
/// going back drops the entries ahead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timeline<T, const LIMIT: usize> {
    entries: VecDeque<T>,
    current: usize,
}

impl<T, const LIMIT: usize> Default for Timeline<T, LIMIT> {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            current: 0,
        }
    }
}

impl<T, const LIMIT: usize> Timeline<T, LIMIT> {
    /// The entries, oldest first.
    #[must_use]
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &T> {
        self.entries.iter()
    }

    /// The place of the entry shown; `None` while there is none.
    #[must_use]
    pub fn current_index(&self) -> Option<usize> {
        (!self.entries.is_empty()).then_some(self.current)
    }

    #[must_use]
    pub fn current(&self) -> Option<&T> {
        self.entries.get(self.current)
    }

    pub fn current_mut(&mut self) -> Option<&mut T> {
        self.entries.get_mut(self.current)
    }

    #[must_use]
    pub fn entry(&self, index: usize) -> Option<&T> {
        self.entries.get(index)
    }

    pub fn entry_mut(&mut self, index: usize) -> Option<&mut T> {
        self.entries.get_mut(index)
    }

    /// Whether the entry shown is the last one.
    #[must_use]
    pub fn is_at_newest(&self) -> bool {
        self.current.saturating_add(1) >= self.entries.len()
    }

    /// Adds `entry` after the one shown, dropping every entry ahead of it.
    pub fn push(&mut self, entry: T) {
        self.entries.truncate(self.current.saturating_add(1));
        self.entries.push_back(entry);
        if self.entries.len() > LIMIT {
            self.entries.pop_front();
        }
        self.current = self.entries.len().saturating_sub(1);
    }

    /// Puts `entry` in the place of the one shown; entries ahead stay.
    pub fn replace(&mut self, entry: T) {
        let Some(shown) = self.current_mut() else {
            return self.push(entry);
        };
        *shown = entry;
    }

    /// Drops the entry at `index`. The one shown stays shown; if it is the one
    /// dropped, the one before it is. An index past the end changes nothing.
    pub fn remove(&mut self, index: usize) {
        if self.entries.remove(index).is_some() && index <= self.current {
            self.current = self.current.saturating_sub(1);
        }
    }

    /// Shows the entry at `index`; an index past the end changes nothing.
    pub fn move_to(&mut self, index: usize) {
        if index < self.entries.len() {
            self.current = index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Timeline;

    fn of(entries: &[u8]) -> Timeline<u8, 3> {
        let mut timeline = Timeline::default();
        for entry in entries {
            timeline.push(*entry);
        }
        timeline
    }

    fn entries(timeline: &Timeline<u8, 3>) -> Vec<u8> {
        timeline.entries().copied().collect()
    }

    #[test]
    fn an_empty_timeline_shows_nothing() {
        let timeline = of(&[]);

        assert_eq!(timeline.current_index(), None);
        assert_eq!(timeline.current(), None);
    }

    #[test]
    fn a_push_after_going_back_drops_the_entries_ahead() {
        let mut timeline = of(&[1, 2, 3]);
        timeline.move_to(0);

        timeline.push(4);

        assert_eq!(entries(&timeline), [1, 4]);
        assert!(timeline.is_at_newest());
    }

    #[test]
    fn the_oldest_entry_is_dropped_past_the_limit() {
        let timeline = of(&[1, 2, 3, 4]);

        assert_eq!(entries(&timeline), [2, 3, 4]);
        assert_eq!(timeline.current(), Some(&4));
    }

    #[test]
    fn a_removal_keeps_the_entry_shown() {
        let mut timeline = of(&[1, 2, 3]);

        timeline.remove(1);
        timeline.remove(7);

        assert_eq!(entries(&timeline), [1, 3]);
        assert_eq!(timeline.current(), Some(&3));
        timeline.remove(1);
        assert_eq!(timeline.current(), Some(&1));
    }

    #[test]
    fn a_replace_keeps_the_entries_ahead_and_a_move_past_the_end_does_nothing() {
        let mut timeline = of(&[1, 2]);
        timeline.move_to(0);
        timeline.replace(9);
        timeline.move_to(2);

        assert_eq!(entries(&timeline), [9, 2]);
        assert_eq!(timeline.current_index(), Some(0));
    }
}
