//! Every other operating system: no answer.

use crate::font::{SystemFontKind, WindowsFont};

/// `None`: there is no Windows to ask.
#[must_use]
pub const fn system_font(_kind: SystemFontKind) -> Option<WindowsFont> {
    None
}

/// `None`: there is no Windows to ask.
#[must_use]
pub const fn text_scale_percent() -> Option<u32> {
    None
}
