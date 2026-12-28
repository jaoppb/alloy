//! [`UndoManager`] — commands done, to be undone and redone in order.
//!
//! The manager keeps the commands and says which one is next; whoever owns the
//! thing a command changed reverts or applies it.

use super::timeline::Timeline;

/// How many steps can be undone.
const UNDO_LIMIT: usize = 100;

/// A command the manager can keep.
pub trait Reversible: Clone {
    /// Takes `next`, done right after this one, into this one step; answers
    /// whether it did.
    fn absorb(&mut self, next: &Self) -> bool;
}

/// The steps in the order done. The entry shown is the last one still done; the
/// `None` it starts with stands for "nothing done".
#[derive(Clone, Debug)]
pub struct UndoManager<C> {
    steps: Timeline<Option<C>, { UNDO_LIMIT + 1 }>,
}

impl<C: Reversible> Default for UndoManager<C> {
    fn default() -> Self {
        let mut steps = Timeline::default();
        steps.push(None);
        Self { steps }
    }
}

impl<C: Reversible> UndoManager<C> {
    /// Records `command` as done, dropping what had been undone.
    pub fn record(&mut self, command: C) {
        if self.absorbed(&command) {
            return;
        }
        self.steps.push(Some(command));
    }

    fn absorbed(&mut self, command: &C) -> bool {
        let newest = self.steps.is_at_newest() && self.steps.current_index() != Some(0);
        let last = self.steps.current_mut().filter(|_| newest);
        last.and_then(Option::as_mut)
            .is_some_and(|last| last.absorb(command))
    }

    /// The command to revert, which counts as undone from now on.
    pub fn undo(&mut self) -> Option<C> {
        let shown = self.steps.current_index()?;
        let before = shown.checked_sub(1)?;
        let command = self.steps.current()?.clone();
        self.steps.move_to(before);
        command
    }

    /// The command to apply again.
    pub fn redo(&mut self) -> Option<C> {
        let after = self.steps.current_index()?.saturating_add(1);
        let command = self.steps.entry(after)?.clone();
        self.steps.move_to(after);
        command
    }

    /// Forgets every step, done or undone.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::{Reversible, UNDO_LIMIT, UndoManager};

    /// A number that absorbs an equal one.
    #[derive(Clone, Debug, PartialEq)]
    struct Step(u32);

    impl Reversible for Step {
        fn absorb(&mut self, next: &Self) -> bool {
            self.0 == next.0
        }
    }

    fn after(steps: &[u32]) -> UndoManager<Step> {
        let mut manager = UndoManager::default();
        for step in steps {
            manager.record(Step(*step));
        }
        manager
    }

    #[test]
    fn undo_and_redo_walk_the_steps_and_stop_at_the_ends() {
        let mut manager = after(&[1, 2]);

        assert_eq!(manager.undo(), Some(Step(2)));
        assert_eq!(manager.undo(), Some(Step(1)));
        assert_eq!(manager.undo(), None);
        assert_eq!(manager.redo(), Some(Step(1)));
        assert_eq!(manager.redo(), Some(Step(2)));
        assert_eq!(manager.redo(), None);
    }

    #[test]
    fn a_new_step_drops_what_was_undone() {
        let mut manager = after(&[1, 2]);
        manager.undo();

        manager.record(Step(3));

        assert_eq!(manager.redo(), None);
        assert_eq!(manager.undo(), Some(Step(3)));
        assert_eq!(manager.undo(), Some(Step(1)));
    }

    #[test]
    fn an_absorbed_step_is_undone_with_the_one_before_it() {
        let mut manager = after(&[7, 7]);

        assert!(manager.undo().is_some());
        assert_eq!(manager.undo(), None);
    }

    #[test]
    fn only_the_newest_steps_are_kept() {
        let steps: Vec<u32> = (0..).take(UNDO_LIMIT + 5).collect();
        let mut manager = after(&steps);

        let undone = std::iter::from_fn(|| manager.undo()).count();

        assert_eq!(undone, UNDO_LIMIT);
    }

    #[test]
    fn a_cleared_manager_has_nothing_to_undo_or_redo() {
        let mut manager = after(&[1, 2]);
        manager.undo();

        manager.clear();

        assert_eq!(manager.undo(), None);
        assert_eq!(manager.redo(), None);
    }
}
