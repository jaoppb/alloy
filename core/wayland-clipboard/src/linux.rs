//! The adapter over `smithay-clipboard`.

use std::io;
use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use smithay_clipboard::Clipboard;

use crate::bound::Bound;

/// The clipboard of one Wayland display.
pub struct WaylandClipboard {
    bound: Bound<Clipboard, Box<dyn Send>>,
}

impl WaylandClipboard {
    /// The clipboard of `display`, or `None` when it is not a Wayland display.
    ///
    /// `display` is kept for as long as the clipboard lives.
    pub fn open<H>(display: Arc<H>) -> Option<Self>
    where
        H: HasDisplayHandle + Send + Sync + ?Sized + 'static,
    {
        let pointer = match display.display_handle().ok()?.as_raw() {
            RawDisplayHandle::Wayland(handle) => handle.display.as_ptr(),
            _ => return None,
        };
        let owner: Box<dyn Send> = Box::new(display);
        // SAFETY: `Clipboard::new` needs `pointer` to be a valid `wl_display` for as
        // long as the `Clipboard` lives. It comes from `display.display_handle()`,
        // whose `DisplayHandle<'_>` can only be built (by an `unsafe` constructor)
        // for a display that stays valid while its source is borrowed. `Bound` owns
        // that source, never hands it out, and drops the `Clipboard` (which joins
        // its thread) before it.
        Bound::new(owner, |_| Some(unsafe { Clipboard::new(pointer) })).map(|bound| Self { bound })
    }

    /// The text on the clipboard. Waits for the program that owns it.
    ///
    /// # Errors
    ///
    /// When the clipboard is empty, holds no text or cannot be read.
    pub fn load(&self) -> io::Result<String> {
        self.bound.dependent().load()
    }

    /// Offers `text` on the clipboard, without waiting.
    pub fn store(&self, text: String) {
        self.bound.dependent().store(text);
    }
}
