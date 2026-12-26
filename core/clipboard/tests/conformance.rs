//! The headless reference passes the suite, through the port's object form.

use clipboard::conformance::run_clipboard_suite;
use clipboard::{Clipboard, ClipboardError, ClipboardText, MemoryClipboard};

#[test]
fn the_memory_clipboard_passes_the_suite() {
    run_clipboard_suite(&mut MemoryClipboard::new());
}

#[test]
fn an_empty_clipboard_has_no_text() {
    assert_eq!(
        MemoryClipboard::new().read_text(),
        Err(ClipboardError::NoText)
    );
}

#[test]
fn a_clone_sees_what_the_other_wrote() {
    let seen = MemoryClipboard::new();
    let mut written = seen.clone();

    written
        .write_text(&ClipboardText::new("shared"))
        .expect("write");

    assert_eq!(seen.held(), Some(ClipboardText::new("shared")));
}

#[test]
fn debug_never_shows_the_text() {
    let text = ClipboardText::new("secret");

    assert_eq!(format!("{text:?}"), "ClipboardText(..)");
}
