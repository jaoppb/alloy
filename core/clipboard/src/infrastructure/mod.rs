//! The adapters. `memory` is the headless reference; the rest exist only in the
//! `system` build.

mod memory;
#[cfg(feature = "system")]
mod system;

pub use memory::MemoryClipboard;
#[cfg(feature = "system")]
pub use system::open_system_clipboard;
