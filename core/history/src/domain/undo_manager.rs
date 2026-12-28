//! [`UndoManager`] — commands done, to be undone and redone in order.
//!
//! The manager keeps the commands and says which one is next; whoever owns the
//! thing a command changed reverts or applies it.

use super::timeline::Timeline;

/// How many steps can be undone.
const UNDO_LIMIT: usize = 100;

/// How much the steps may hold together. The newest step is kept even when it
/// alone holds more.
const UNDO_BYTES: usize = 8 * 1024 * 1024;

/// A command the manager can keep.
pub trait Reversible: Clone {
    /// Takes `next`, done right after this one, into this one step; answers
    /// whether it did.
    fn absorb(&mut self, next: &Self) -> bool;

    /// How many bytes keeping this step holds.
    fn bytes(&self) -> usize;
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
    /// Records `command` as done, dropping what had been undone, and then the
    /// oldest steps the limits have no room for.
    pub fn record(&mut self, command: C) {
        if !self.absorbed(&command) {
            self.steps.push(Some(command));
            self.forget_past_limit();
        }
        self.forget_past_budget();
    }

    /// Past the step limit the timeline drops the `None` and leaves the oldest
    /// step first, where it cannot be undone: that entry becomes the `None`.
    fn forget_past_limit(&mut self) {
        if let Some(oldest) = self.steps.entry_mut(0) {
            *oldest = None;
        }
    }

    /// The entry after the `None` is the oldest step; the newest is never
    /// dropped.
    fn forget_past_budget(&mut self) {
        while self.steps.entries().len() > 2 && self.held_bytes() > UNDO_BYTES {
            self.steps.remove(1);
        }
    }

    fn held_bytes(&self) -> usize {
        self.steps
            .entries()
            .flatten()
            .map(Reversible::bytes)
            .fold(0, usize::saturating_add)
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
    use super::{Reversible, UNDO_BYTES, UNDO_LIMIT, UndoManager};

    /// A number that absorbs an equal one.
    #[derive(Clone, Debug, PartialEq)]
    struct Step(u32);

    impl Reversible for Step {
        fn absorb(&mut self, next: &Self) -> bool {
            self.0 == next.0
        }

        fn bytes(&self) -> usize {
            usize::try_from(self.0).unwrap_or(usize::MAX)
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

    /// A step holding `eighths` eighths of the budget, and a little more so
    /// that equal ones do not run together.
    fn holding(eighths: usize, mark: usize) -> Step {
        let bytes = (UNDO_BYTES / 8)
            .saturating_mul(eighths)
            .saturating_add(mark);
        Step(u32::try_from(bytes).unwrap_or(u32::MAX))
    }

    fn undone(manager: &mut UndoManager<Step>) -> Vec<Step> {
        std::iter::from_fn(|| manager.undo()).collect()
    }

    #[test]
    fn the_oldest_steps_are_dropped_past_the_byte_budget() {
        let mut manager = UndoManager::default();
        for mark in [0, 1, 2] {
            manager.record(holding(3, mark));
        }

        assert_eq!(undone(&mut manager), [holding(3, 2), holding(3, 1)]);
    }

    #[test]
    fn the_newest_step_is_kept_however_large() {
        let mut manager = after(&[1, 2]);

        manager.record(holding(9, 0));

        assert_eq!(undone(&mut manager), [holding(9, 0)]);
    }

    #[test]
    fn a_step_recorded_after_an_undo_is_not_taken_into_the_one_shown() {
        let mut manager = after(&[1, 2]);
        manager.undo();

        manager.record(Step(1));

        assert_eq!(undone(&mut manager), [Step(1), Step(1)]);
    }

    /// `big` first, then enough small steps to fill the step limit, and `last`.
    fn past_the_step_limit(big: Step, last: Step) -> UndoManager<Step> {
        let mut manager = UndoManager::default();
        manager.record(big);
        for small in (1..).take(UNDO_LIMIT - 1) {
            manager.record(Step(small));
        }
        manager.record(last);
        manager
    }

    #[test]
    fn the_step_pushed_past_the_limit_holds_no_bytes() {
        let manager = past_the_step_limit(holding(3, 0), Step(1_000));

        let small: usize = (1..UNDO_LIMIT).sum();
        assert_eq!(manager.held_bytes(), small + 1_000);
        assert_eq!(manager.steps.entry(0), Some(&None));
    }

    #[test]
    fn a_step_past_the_limit_counts_for_nothing_in_the_byte_budget() {
        let mut manager = past_the_step_limit(holding(5, 0), holding(4, 1));

        assert!(manager.held_bytes() <= UNDO_BYTES);
        assert_eq!(undone(&mut manager).len(), UNDO_LIMIT);
    }
}
