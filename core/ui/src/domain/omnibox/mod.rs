//! The omnibox's text, cursor and the destination its input resolves to.

mod buffer;
mod classifier;
mod edit_key;
mod gap_buffer;
mod paste_gate;
mod pasted_text;
mod state;

pub use buffer::{CursorPosition, OmniboxBuffer};
pub use classifier::{OmniboxClassifier, OmniboxDestination, SearchTemplate};
pub use edit_key::EditKey;
pub use gap_buffer::GapBuffer;
pub use paste_gate::{PasteGate, PasteTicket};
pub use pasted_text::PastedText;
pub use state::OmniboxState;
