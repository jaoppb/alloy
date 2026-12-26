//! The system clipboard: `smithay-clipboard` on Wayland, `arboard` elsewhere
//! (`ADR-0033`).

use std::sync::Arc;

use raw_window_handle::HasDisplayHandle;
use wayland_clipboard::WaylandClipboard;

use crate::application::ports::Clipboard;
use crate::domain::{ClipboardError, ClipboardText};

/// The clipboard of the host `display` belongs to. `display` is kept for as long
/// as the clipboard needs it.
///
/// # Errors
///
/// [`ClipboardError::Unavailable`] when the host offers none.
pub fn open_system_clipboard<H>(display: Arc<H>) -> Result<Box<dyn Clipboard>, ClipboardError>
where
    H: HasDisplayHandle + Send + Sync + ?Sized + 'static,
{
    if let Some(wayland) = WaylandClipboard::open(display) {
        return Ok(Box::new(Wayland(wayland)));
    }
    let native = arboard::Clipboard::new().map_err(|error| ClipboardError::Unavailable {
        reason: error.to_string(),
    })?;
    Ok(Box::new(Native(native)))
}

struct Wayland(WaylandClipboard);

impl Clipboard for Wayland {
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError> {
        // `smithay-clipboard` words an empty clipboard and a non-text one as
        // ordinary I/O errors, so they arrive as `Failed` with its reason.
        let text = self.0.load().map_err(|error| ClipboardError::Failed {
            reason: error.to_string(),
        })?;
        Ok(ClipboardText::new(text))
    }

    fn write_text(&mut self, text: &ClipboardText) -> Result<(), ClipboardError> {
        self.0.store(text.as_str().to_owned());
        Ok(())
    }
}

/// X11, Windows and macOS.
struct Native(arboard::Clipboard);

impl Clipboard for Native {
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError> {
        match self.0.get_text() {
            Ok(text) => Ok(ClipboardText::new(text)),
            Err(arboard::Error::ContentNotAvailable) => Err(ClipboardError::NoText),
            Err(error) => Err(ClipboardError::Failed {
                reason: error.to_string(),
            }),
        }
    }

    fn write_text(&mut self, text: &ClipboardText) -> Result<(), ClipboardError> {
        self.0
            .set_text(text.as_str())
            .map_err(|error| ClipboardError::Failed {
                reason: error.to_string(),
            })
    }
}
