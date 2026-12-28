//! The saved history on disk (#501, ADR-0039): one file, owned by the first
//! process that locks it.

use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};

use browser::{SAVED_BYTES_LIMIT, SavedHistories, SavedHistoryError, SessionHistory};
use platform::StateStorage;

use crate::error::AlloyError;

const HISTORY_FILE: &str = "history";
const WRITTEN_FILE: &str = "history.new";
/// Locked while a process owns the history; not empty while its session runs.
const LOCK_FILE: &str = "history.lock";

/// The history file, locked for this process until dropped.
pub struct HistoryFile<S> {
    storage: S,
    directory: PathBuf,
    lock: File,
    saved: SavedHistories,
    /// `false` for a file that is not to be replaced.
    writable: bool,
    crashed: bool,
}

impl<S: StateStorage> HistoryFile<S> {
    /// Locks and reads the history under `storage`'s state directory. A file
    /// that cannot be read gives an empty history and a warning.
    ///
    /// # Errors
    ///
    /// [`AlloyError::HistoryInUse`] while another process holds it, else why
    /// there is no place to keep it.
    pub fn open(storage: S) -> Result<Self, AlloyError> {
        let directory = storage
            .state_directory()
            .ok_or(AlloyError::NoStateDirectory)?;
        storage.create_private_directory(&directory)?;
        let mut lock = storage.open_private_file(&directory.join(LOCK_FILE))?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => AlloyError::HistoryInUse,
            TryLockError::Error(source) => AlloyError::History(source),
        })?;
        let mut mark = Vec::new();
        lock.read_to_end(&mut mark)?;
        let (saved, writable) = read(&directory.join(HISTORY_FILE));
        Ok(Self {
            storage,
            directory,
            lock,
            saved,
            writable,
            crashed: !mark.is_empty(),
        })
    }

    /// Whether the last session ended without [`Self::end_session`].
    #[must_use]
    pub const fn crashed(&self) -> bool {
        self.crashed
    }

    /// The history to show.
    #[must_use]
    pub fn shown(&self) -> SessionHistory {
        self.saved.active().cloned().unwrap_or_default()
    }

    /// Marks a session as running.
    ///
    /// # Errors
    ///
    /// The mark could not be written.
    pub fn begin_session(&mut self) -> io::Result<()> {
        self.mark(b"running\n")
    }

    /// Marks the session as ended normally.
    ///
    /// # Errors
    ///
    /// The mark could not be removed.
    pub fn end_session(&mut self) -> io::Result<()> {
        self.mark(b"")
    }

    /// Puts `history` in the place of the one shown and replaces the file with
    /// it, whole or not at all.
    ///
    /// # Errors
    ///
    /// The file could not be written; the old one stays.
    pub fn save(&mut self, history: SessionHistory) -> io::Result<()> {
        if !self.writable {
            return Ok(());
        }
        self.saved.replace_active(history);
        let written = self.directory.join(WRITTEN_FILE);
        remove_if_there(&written)?;
        let mut file = self.storage.create_private_file(&written)?;
        file.write_all(self.saved.encode().as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&written, self.directory.join(HISTORY_FILE))?;
        self.storage.sync_directory(&self.directory)
    }

    /// Deletes the saved history, every one of it.
    ///
    /// # Errors
    ///
    /// A file could not be deleted.
    pub fn clear(mut self) -> io::Result<()> {
        remove_if_there(&self.directory.join(WRITTEN_FILE))?;
        remove_if_there(&self.directory.join(HISTORY_FILE))?;
        self.storage.sync_directory(&self.directory)?;
        self.end_session()
    }

    fn mark(&mut self, mark: &[u8]) -> io::Result<()> {
        self.lock.set_len(0)?;
        self.lock.rewind()?;
        self.lock.write_all(mark)?;
        self.lock.sync_data()
    }
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The histories at `path`, and whether the file may be replaced. No warning
/// here names an address or a title.
fn read(path: &Path) -> (SavedHistories, bool) {
    let bytes = match bytes_of(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            let missing = error.kind() == io::ErrorKind::NotFound;
            tracing::warn!(%error, "no saved history was read; starting with an empty one");
            return (SavedHistories::default(), missing);
        }
    };
    match SavedHistories::decode(&bytes) {
        Ok(saved) => {
            if saved.histories().len() > 1 {
                tracing::warn!(
                    histories = saved.histories().len(),
                    "this version shows one saved history and keeps the others as they are"
                );
            }
            (saved, true)
        }
        Err(error) => {
            tracing::warn!(%error, "starting with an empty history");
            (SavedHistories::default(), error != SavedHistoryError::Newer)
        }
    }
}

/// At most one byte more than can be decoded, from a regular file only: a pipe
/// would never answer.
fn bytes_of(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the saved history is not a regular file",
        ));
    }
    let limit = u64::try_from(SAVED_BYTES_LIMIT).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
#[path = "history_file_tests.rs"]
mod tests;
