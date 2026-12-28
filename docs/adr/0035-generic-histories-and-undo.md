# ADR-0035: One Generic History for Back/Forward and Undo

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-26

---

## Context and Problem Statement

The address bar needs undo and redo (#516), and `core/browser` already keeps a list of pages with a place in it (#372).
Both are a bounded history that drops what is ahead when something new is added. Where does that live, and who owns what
can be undone?

---

## Decision Drivers

- `core/ui` and `core/browser` are siblings that must not depend on each other (ADR-0026).
- Undo should serve later text fields without a second implementation.
- Back and forward must behave as before.

---

## Considered Options

1. A history inside the address bar, leaving the session history as it is.
2. A generic leaf crate, with a history owned by each component.
3. A generic leaf crate, used by the session history and by one application-wide undo manager.

---

## Decision Outcome

Option 3, asked for by the person in the design session of #516.

- `core/history` is a leaf with no dependencies (`arch-lint` `history-isolated`). `Timeline<T, LIMIT>` is the entries
  and the one shown. `UndoManager<C: Reversible>` records commands on a `Timeline`; a command may absorb the next one,
  so that a run of typing is one step.
- `core/browser`'s `SessionHistory` is a `Timeline<HistoryEntry, 50>`. Its behaviour and tests did not change.
- `alloy`'s `BrowserApp` owns the one `UndoManager`. `core/ui` hands it each edit and the end of editing
  (`UiController::take_journal`), asks for undo and redo as `UiEffect`s, and reverts what the manager hands back
  (ADR-0026's effect seam).
- The manager records text edits only. Navigation shares the `Timeline` type, never the manager: Ctrl+Z does not go back
  a page.

---

## Consequences

- A second editable field needs its edits tagged with their field before they share the manager.
- An edit keeps the text before and after it, so the history is bounded twice: 100 steps, and 8 MiB of kept text between
  them. The oldest steps are dropped first. The newest is kept even when it alone is larger.
- The text of the address bar has no limit of its own: `PastedText::MAX_BYTES` (32 KiB) limits one paste.
- Undo history ends with the editing: submit, Escape or a new address.
