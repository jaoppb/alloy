//! Pure data: no I/O, no dependencies.

mod timeline;
mod undo_manager;

pub use timeline::Timeline;
pub use undo_manager::{Reversible, UndoManager};
