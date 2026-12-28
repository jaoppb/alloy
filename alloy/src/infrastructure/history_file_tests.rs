#![allow(clippy::unwrap_used)]

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use browser::{SavedHistories, SessionHistory};
use platform::{HostPlatform, StateStorage};

use super::HistoryFile;
use crate::application::ports::HistoryKeeper;
use crate::error::AlloyError;
use crate::infrastructure::thread_history::ThreadHistoryWriter;

/// The host's storage over a directory of the test's own, removed on drop.
#[derive(Clone)]
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("history-{}-{number}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("history")
    }

    fn open(&self) -> HistoryFile<Self> {
        HistoryFile::open(self.clone()).unwrap()
    }

    fn write(&self, text: &str) {
        fs::create_dir_all(&self.0).unwrap();
        fs::write(self.file(), text).unwrap();
    }

    fn remove(&self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl StateStorage for Scratch {
    fn state_directory(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }

    fn create_private_directory(&self, directory: &Path) -> io::Result<()> {
        HostPlatform::new().create_private_directory(directory)
    }

    fn open_private_file(&self, path: &Path) -> io::Result<File> {
        HostPlatform::new().open_private_file(path)
    }

    fn create_private_file(&self, path: &Path) -> io::Result<File> {
        HostPlatform::new().create_private_file(path)
    }

    fn sync_directory(&self, directory: &Path) -> io::Result<()> {
        HostPlatform::new().sync_directory(directory)
    }
}

const TWO: &str = "alloy-history 1\nactive 1\n\
                   history 0\nentry 1 - -\thttp://other.test/\tOther\n\
                   history 0\nentry 1 - -\thttp://shown.test/\tShown\nend\n";

fn history_of(address: &str) -> SessionHistory {
    let text = format!("alloy-history 1\nactive 0\nhistory 0\nentry 1 - -\t{address}\t\nend\n");
    let saved = SavedHistories::decode(text.as_bytes()).unwrap();
    saved.active().unwrap().clone()
}

#[test]
fn what_was_saved_is_shown_at_the_next_open() {
    let scratch = Scratch::new();
    let mut file = scratch.open();
    assert_eq!(file.shown(), SessionHistory::default());

    file.save(history_of("http://a.test/")).unwrap();
    drop(file);

    assert_eq!(scratch.open().shown(), history_of("http://a.test/"));
    assert!(!scratch.0.join("history.new").exists());
    scratch.remove();
}

#[test]
fn the_histories_not_shown_are_kept() {
    let scratch = Scratch::new();
    scratch.write(TWO);
    let mut file = scratch.open();

    file.save(history_of("http://new.test/")).unwrap();

    let text = fs::read_to_string(scratch.file()).unwrap();
    assert!(text.contains("http://other.test/\tOther"), "{text}");
    assert!(!text.contains("shown.test"), "{text}");
    scratch.remove();
}

#[test]
fn a_damaged_file_is_replaced_and_a_newer_one_is_left_alone() {
    for (text, replaced) in [("junk", true), ("alloy-history 2\ntabs\n", false)] {
        let scratch = Scratch::new();
        scratch.write(text);
        let mut file = scratch.open();
        assert_eq!(file.shown(), SessionHistory::default(), "{text:?}");

        file.save(history_of("http://a.test/")).unwrap();

        let now = fs::read_to_string(scratch.file()).unwrap();
        assert_eq!(now != text, replaced, "{text:?}");
        scratch.remove();
    }
}

#[test]
fn a_history_that_cannot_be_read_is_not_an_error() {
    let scratch = Scratch::new();
    fs::create_dir_all(scratch.file()).unwrap();

    assert_eq!(scratch.open().shown(), SessionHistory::default());
    scratch.remove();
}

#[test]
fn only_one_owner_at_a_time() {
    let scratch = Scratch::new();
    let first = scratch.open();

    let second = HistoryFile::open(scratch.clone());

    assert!(matches!(second, Err(AlloyError::HistoryInUse)));
    drop(first);
    drop(scratch.open());
    scratch.remove();
}

#[test]
fn a_session_closed_is_not_a_crash_and_one_dropped_is() {
    let scratch = Scratch::new();
    let writer = ThreadHistoryWriter::spawn(scratch.open()).unwrap();
    writer.keep(history_of("http://a.test/"));
    drop(writer);

    let file = scratch.open();
    assert!(file.crashed());
    assert_eq!(file.shown(), history_of("http://a.test/"));

    let writer = Box::new(ThreadHistoryWriter::spawn(file).unwrap());
    writer.close(history_of("http://b.test/"));

    let file = scratch.open();
    assert!(!file.crashed());
    assert_eq!(file.shown(), history_of("http://b.test/"));
    drop(file);
    scratch.remove();
}

#[test]
fn clearing_removes_every_history() {
    let scratch = Scratch::new();
    scratch.write(TWO);
    let mut file = scratch.open();
    file.begin_session().unwrap();

    file.clear().unwrap();

    assert!(!scratch.file().exists());
    assert!(!scratch.open().crashed());
    scratch.remove();
}
