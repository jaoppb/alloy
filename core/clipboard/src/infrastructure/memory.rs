//! [`MemoryClipboard`] — the headless reference.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::application::ports::Clipboard;
use crate::domain::{ClipboardError, ClipboardText};

/// A clipboard in memory. Clones share it, so a test keeps one to see what the
/// code under test wrote and to play the other program.
#[derive(Clone, Debug, Default)]
pub struct MemoryClipboard {
    held: Arc<Mutex<Option<ClipboardText>>>,
}

impl MemoryClipboard {
    /// An empty clipboard.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What it holds, if it holds text.
    #[must_use]
    pub fn held(&self) -> Option<ClipboardText> {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Option<ClipboardText>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clipboard for MemoryClipboard {
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError> {
        self.held().ok_or(ClipboardError::NoText)
    }

    fn write_text(&mut self, text: &ClipboardText) -> Result<(), ClipboardError> {
        *self.lock() = Some(text.clone());
        Ok(())
    }
}
