# ADR-0039: The Session History Is Kept in a File of Our Own Format

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-28

---

## Context and Problem Statement

The session history (#372) is lost when Alloy closes (#501). Keeping it writes a record of the visited pages to disk,
and reads back a file anything may have changed. What is kept, where, in what format, and who writes it?

---

## Decision Drivers

- The event loop never waits for a disk (ADR-0019), and `core/browser` does no I/O (ADR-0026).
- Per-OS answers live in `core/platform` (ADR-0022).
- The file is untrusted input.
- Tabs (#546) will have one history each; a file written now must have room for them.

---

## Considered Options

1. A serialization crate and a format such as JSON.
2. A small versioned text format of our own.
3. SQLite, as other browsers use.

---

## Decision Outcome

Option 2. The data is a few lists of at most 50 entries; neither a database nor a dependency earns its place.

**What is kept.** For each entry the address (with query and fragment), the title, the scroll offset and which document
it belongs to; failed pages too. No page contents and no age limit. The file holds up to 16 histories and which one is
active. This version shows the active one and writes only that one; the others are written back unchanged, and a warning
says so. There is no tab support.

**Format.** `core/browser` encodes and decodes it (`SavedHistories`), purely. The first line carries the version.
Counts, address and title lengths and the size of the file are bounded; an error names a line, never its content. A
missing or damaged file gives an empty history and a warning, and the next save replaces it. A file of a **newer**
version gives the same, but is **never overwritten**. The `history_file` fuzz target covers the decoder.

**Where.** `$XDG_STATE_HOME/alloy/` (else `$HOME/.local/state/alloy/`) on Linux,
`$HOME/Library/Application Support/alloy/` on macOS, `%LOCALAPPDATA%\alloy\` on Windows, through
`platform::StateStorage`. On Linux and macOS the directory is `0700` and the files `0600`. On Windows they inherit the
permissions of `%LOCALAPPDATA%` (the account, SYSTEM and administrators); setting an access list would need `unsafe`
code or a dependency.

**Writing.** A thread writes the latest history it was given: a new file, synced, renamed over the old one, then the
directory synced. It is given the history when an entry is added, replaced, left or returned to, and once more when the
session ends. Scrolling alone writes nothing.

**Several processes.** The first locks `history.lock` and alone reads and writes. Later ones start empty, save nothing
and warn.

**Crashes.** The lock file is not empty while a session runs. A start that finds it so restores the history but does not
open a page unasked, so a page that ends Alloy is not loaded again by a bare `alloy`.

**The user's control.** Saving is on by default. `--no-history` and `ALLOY_HISTORY=off` neither read nor write;
`--clear-history` deletes the file. Persistent settings are #545.

---

## Consequences

- A crash loses the scroll position since the last save.
- A killed process, such as by Ctrl+C in the terminal, counts as a crash.
- A change to what an entry holds needs a new version and a reader for the old one.
