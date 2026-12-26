//! The rules every [`Clipboard`] obeys (`ADR-0011` item 6).
//!
//! It writes to the clipboard it is given, so run it against the headless
//! reference or a clipboard nobody else is using.

#![allow(clippy::panic, clippy::expect_used)]

use crate::application::ports::Clipboard;
use crate::domain::ClipboardText;

/// Panics on the first rule `clipboard` breaks.
pub fn run_clipboard_suite(clipboard: &mut dyn Clipboard) {
    check_round_trip(clipboard, "https://example.com/a?b=1#c");
    check_round_trip(clipboard, "several\nlines\twith ünïcode 🦀");
    check_round_trip(clipboard, "replaces what was there");
}

/// What was written is read back unchanged, more than once.
fn check_round_trip(clipboard: &mut dyn Clipboard, text: &str) {
    let written = ClipboardText::new(text);
    clipboard.write_text(&written).expect("write_text");
    for _ in 0..2 {
        let read = clipboard.read_text().expect("read_text");
        assert_eq!(read, written, "read_text must return what was written");
    }
}
