//! # `clipboard` — the `Clipboard` port
//!
//! Text to and from the system clipboard (`PRD-011`, `ADR-0033`), under the
//! `ADR-0011` Replaceable Port Contract. Mechanism only: what a paste may
//! contain is the caller's rule (the address bar's is in `core/ui`), and *when*
//! to wait is the caller's too — a read waits for another program, so `alloy`
//! runs the port on its own threads (`ADR-0019`).
//!
//! ## Layout (`ADR-0010`)
//!
//! - [`domain`] — [`ClipboardText`] and [`ClipboardError`].
//! - [`application`] — the [`Clipboard`] port and its [`conformance`] suite.
//! - [`infrastructure`] — [`MemoryClipboard`], the headless reference, and in
//!   the `system` build the adapters `open_system_clipboard` chooses between.

#![forbid(unsafe_code)]

pub mod application;
pub mod domain;
pub mod infrastructure;

/// The observable version of this port's vocabulary (`ADR-0011` item 3). A
/// change after the freeze needs a migration note in `PRD-011`.
///
/// `1`: `read_text` and `write_text` over UTF-8 text (#498).
pub const PORT_SCHEMA_VERSION: u32 = 1;

pub use application::conformance;
pub use application::ports::Clipboard;
pub use domain::{ClipboardError, ClipboardText};
pub use infrastructure::MemoryClipboard;
#[cfg(feature = "system")]
pub use infrastructure::open_system_clipboard;
