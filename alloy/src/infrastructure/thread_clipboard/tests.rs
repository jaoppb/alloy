#![allow(clippy::unwrap_used)]

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use clipboard::{Clipboard, ClipboardError, ClipboardText, MemoryClipboard};
use ui::{PasteGate, PasteTicket};

use super::ThreadClipboard;
use crate::application::clipboard_access::{ClipboardAccess, PasteReply};

fn ticket() -> PasteTicket {
    PasteGate::default().issue()
}

fn threads_over(shared: &MemoryClipboard) -> ThreadClipboard {
    ThreadClipboard::spawn(Box::new(shared.clone()), Box::new(shared.clone())).unwrap()
}

fn answer(clipboard: &ThreadClipboard) -> PasteReply {
    (0..5000)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(1));
            clipboard.next_paste()
        })
        .unwrap()
}

/// A program that owns the clipboard and answers only when released.
struct SilentOwner(Receiver<()>);

impl Clipboard for SilentOwner {
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError> {
        let _ = self.0.recv();
        Err(ClipboardError::NoText)
    }

    fn write_text(&mut self, _text: &ClipboardText) -> Result<(), ClipboardError> {
        Ok(())
    }
}

#[test]
fn a_paste_is_answered_with_its_ticket() {
    let mut shared = MemoryClipboard::new();
    shared.write_text(&ClipboardText::new("held")).unwrap();
    let clipboard = threads_over(&shared);

    clipboard.request_paste(ticket());
    let reply = answer(&clipboard);

    assert_eq!(reply.ticket, ticket());
    assert_eq!(reply.outcome, Ok(ClipboardText::new("held")));
}

#[test]
fn closing_finishes_the_writes_still_queued() {
    let shared = MemoryClipboard::new();
    let clipboard = threads_over(&shared);

    clipboard.copy(ClipboardText::new("last words")).unwrap();
    drop(clipboard);

    assert_eq!(shared.held(), Some(ClipboardText::new("last words")));
}

#[test]
fn a_read_that_never_returns_holds_up_neither_writes_nor_closing() {
    let (release, silent) = channel();
    let shared = MemoryClipboard::new();
    let clipboard =
        ThreadClipboard::spawn(Box::new(SilentOwner(silent)), Box::new(shared.clone())).unwrap();

    clipboard.request_paste(ticket());
    clipboard.copy(ClipboardText::new("still works")).unwrap();
    assert!(clipboard.next_paste().is_none());
    let started = Instant::now();
    drop(clipboard);

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(shared.held(), Some(ClipboardText::new("still works")));
    drop(release);
}
