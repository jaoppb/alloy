//! [`TextEdit`] — one change to the address bar, as a command that can be
//! undone.

use history::Reversible;

/// The text and what was selected in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) text: String,
    pub(super) anchor: Option<usize>,
    pub(super) caret: usize,
}

/// Which edits run together into one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditKind {
    /// Typed characters.
    Typing,
    /// Single deletions.
    Erasing,
    /// A step of its own: a paste, a cut, a word or a selection removed.
    Whole,
}

/// The bar before and after one change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub(super) kind: EditKind,
    /// Changes whenever the caret is moved by hand, which ends a run.
    pub(super) run: u64,
    pub(super) before: Snapshot,
    pub(super) after: Snapshot,
}

impl Reversible for TextEdit {
    fn absorb(&mut self, next: &Self) -> bool {
        let runs = self.kind != EditKind::Whole && self.kind == next.kind;
        let absorbed = runs && self.run == next.run;
        if absorbed {
            self.after.clone_from(&next.after);
        }
        absorbed
    }

    fn bytes(&self) -> usize {
        let before = self.before.text.len();
        before.saturating_add(self.after.text.len())
    }
}

/// What the bar has for the undo history since it was last asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditJournal {
    ended: bool,
    edit: Option<TextEdit>,
}

impl EditJournal {
    /// Editing ended: what was recorded before can no longer be undone.
    pub(super) fn end(&mut self) {
        self.ended = true;
        self.edit = None;
    }

    pub(super) fn record(&mut self, edit: TextEdit) {
        self.edit = Some(edit);
    }

    /// Whether the history recorded so far is to be forgotten.
    #[must_use]
    pub const fn ended(&self) -> bool {
        self.ended
    }

    /// The change to record, after forgetting if [`Self::ended`].
    #[must_use]
    pub fn into_edit(self) -> Option<TextEdit> {
        self.edit
    }
}
