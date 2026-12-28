//! The omnibox's text, cursor and the destination its input resolves to.

mod buffer;
mod classifier;
mod cut_request;
mod edit_gate;
mod edit_key;
mod gap_buffer;
mod motion;
mod pasted_text;
mod state;
mod text_edit;
mod text_units;

pub use buffer::{CursorPosition, OmniboxBuffer};
pub use classifier::{OmniboxClassifier, OmniboxDestination, SearchTemplate};
pub use cut_request::CutRequest;
pub use edit_gate::{EditGate, EditTicket};
pub use edit_key::EditKey;
pub use gap_buffer::GapBuffer;
pub use motion::Motion;
pub use pasted_text::PastedText;
pub use state::OmniboxState;
pub use text_edit::{EditJournal, TextEdit};
