//! The font vocabulary the host OS answers in: which generic family is
//! wanted, and where installed font files can be found.

use std::path::{Path, PathBuf};

/// The CSS generic font families a host OS maps to an installed face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum GenericFamily {
    /// `sans-serif`.
    SansSerif,
    /// `serif`.
    Serif,
    /// `monospace`.
    Monospace,
}

/// The directories to scan for installed fonts, most preferred first.
///
/// A directory that does not exist is the scanner's to skip, never an error:
/// a minimal CI image is a legitimate host with no fonts at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontDirectories {
    directories: Vec<PathBuf>,
}

impl FontDirectories {
    /// No directories yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            directories: Vec::new(),
        }
    }

    /// Appends `directory`, least preferred so far.
    pub fn push(&mut self, directory: PathBuf) {
        self.directories.push(directory);
    }

    /// The directories, most preferred first.
    pub fn iter(&self) -> impl Iterator<Item = &Path> + '_ {
        self.directories.iter().map(PathBuf::as_path)
    }

    /// Whether this host names no font directory at all.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.directories.is_empty()
    }
}

impl FromIterator<PathBuf> for FontDirectories {
    fn from_iter<I: IntoIterator<Item = PathBuf>>(iter: I) -> Self {
        Self {
            directories: iter.into_iter().collect(),
        }
    }
}

/// The family names a host has for one CSS generic, most preferred first.
///
/// Not exhaustive by design: the caller takes the first that is installed.
/// Names, not paths, so bold and italic come from the same family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontCandidates {
    names: &'static [&'static str],
}

impl FontCandidates {
    /// The candidates `names`, most preferred first.
    #[must_use]
    pub const fn new(names: &'static [&'static str]) -> Self {
        Self { names }
    }

    /// The candidate family names, most preferred first.
    pub fn iter(&self) -> impl Iterator<Item = &'static str> + use<> {
        self.names.iter().copied()
    }

    /// Whether this host knows no family for the generic.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}
