//! Targets without mode bits: a file takes the permissions of its directory.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

pub(super) fn create_directory(directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)
}

pub(super) fn open_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

pub(super) fn create_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// A directory cannot be opened as a file here; the rename is left to the file
/// system.
pub(super) fn sync_directory(_directory: &Path) -> io::Result<()> {
    Ok(())
}
