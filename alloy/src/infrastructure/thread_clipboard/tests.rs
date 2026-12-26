#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use clipboard::{Clipboard, ClipboardError, ClipboardText, MemoryClipboard};
use ui::{CutRequest, EditGate, EditTicket};

use super::ThreadClipboard;
use crate::application::clipboard_access::{ClipboardAccess, ClipboardReply};

fn ticket() -> EditTicket {
    EditGate::default().issue()
}

fn threads_over(shared: &MemoryClipboard) -> ThreadClipboard {
    ThreadClipboard::spawn(Box::new(shared.clone()), Box::new(shared.clone())).unwrap()
}

fn answer(clipboard: &ThreadClipboard) -> ClipboardReply {
    (0..5000)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(1));
            clipboard.next_reply()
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

    let ClipboardReply::Paste {
        ticket: answered,
        outcome,
    } = reply
    else {
        panic!("expected a paste reply, got {reply:?}");
    };
    assert_eq!(answered, ticket());
    assert_eq!(outcome, Ok(ClipboardText::new("held")));
}

/// A program that holds the clipboard, so that nothing can be written.
struct Occupied;

impl Clipboard for Occupied {
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError> {
        Err(ClipboardError::NoText)
    }

    fn write_text(&mut self, _text: &ClipboardText) -> Result<(), ClipboardError> {
        Err(ClipboardError::Failed {
            reason: "occupied".to_owned(),
        })
    }
}

fn cut_outcome(clipboard: &ThreadClipboard) -> Result<(), ClipboardError> {
    let cut = CutRequest::new(ticket(), ClipboardText::new("address"));
    clipboard.request_cut(cut)?;
    let reply = answer(clipboard);
    let ClipboardReply::Cut { outcome, .. } = reply else {
        return Err(ClipboardError::NoText);
    };
    outcome
}

#[test]
fn a_cut_is_answered_with_what_the_write_came_to() {
    let shared = MemoryClipboard::new();

    assert_eq!(cut_outcome(&threads_over(&shared)), Ok(()));
    assert_eq!(shared.held(), Some(ClipboardText::new("address")));

    let refusing = ThreadClipboard::spawn(Box::new(Occupied), Box::new(Occupied)).unwrap();
    assert!(cut_outcome(&refusing).is_err());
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
    assert!(clipboard.next_reply().is_none());
    let started = Instant::now();
    drop(clipboard);

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(shared.held(), Some(ClipboardText::new("still works")));
    drop(release);
}
