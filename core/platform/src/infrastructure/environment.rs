//! Environment lookups shared by the Unix-like targets.

use std::ffi::OsString;
use std::path::PathBuf;

/// `value` as a directory, if it is an absolute path: a relative one is to be
/// ignored (XDG Base Directory).
pub(super) fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

/// The user's home directory, if the environment names one. Windows uses
/// `%WINDIR%` / `%LOCALAPPDATA%` instead, so only Unix targets compile this.
pub(super) fn home_directory() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}
