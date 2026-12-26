//! Hosts without Wayland: there is never a clipboard to open.

use core::convert::Infallible;
use std::io;
use std::sync::Arc;

/// The clipboard of one Wayland display; none exists on this host.
pub struct WaylandClipboard {
    never: Infallible,
}

impl WaylandClipboard {
    /// Always `None`: this host has no Wayland display.
    #[must_use]
    pub fn open<H: ?Sized>(_display: Arc<H>) -> Option<Self> {
        None
    }

    /// # Errors
    ///
    /// Unreachable: no value of this type exists.
    pub fn load(&self) -> io::Result<String> {
        match self.never {}
    }

    /// Unreachable: no value of this type exists.
    pub fn store(&self, _text: String) {
        match self.never {}
    }
}
