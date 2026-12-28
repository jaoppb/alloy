//! Where the host keeps a user's state, and how a file there is kept private.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// The files the browser keeps between runs.
///
/// "Private" means, on Linux and macOS, readable by the owner alone (a
/// directory of mode `0700`, files of `0600`). On Windows it means the
/// permissions inherited from the parent, which under `%LOCALAPPDATA%` are the
/// account, SYSTEM and administrators; no access list is set.
pub trait StateStorage {
    /// The browser's own state directory; `None` when the environment names no
    /// place for one. It may not exist yet.
    fn state_directory(&self) -> Option<PathBuf>;

    /// Creates `directory` and its parents, and makes `directory` private.
    ///
    /// # Errors
    ///
    /// Whatever the host answers.
    fn create_private_directory(&self, directory: &Path) -> io::Result<()>;

    /// Opens `path` for reading and writing, creating it private and keeping
    /// what it holds.
    ///
    /// # Errors
    ///
    /// Whatever the host answers.
    fn open_private_file(&self, path: &Path) -> io::Result<File>;

    /// Creates a new private file at `path`, for writing.
    ///
    /// # Errors
    ///
    /// Whatever the host answers, also when `path` exists.
    fn create_private_file(&self, path: &Path) -> io::Result<File>;

    /// Makes a rename inside `directory` durable, where the host can.
    ///
    /// # Errors
    ///
    /// Whatever the host answers.
    fn sync_directory(&self, directory: &Path) -> io::Result<()>;
}
