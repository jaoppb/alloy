//! macOS font install locations.

use std::path::PathBuf;

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;
use crate::infrastructure::environment::home_directory;

pub(super) fn font_directories() -> FontDirectories {
    let mut directories: FontDirectories = [
        PathBuf::from("/System/Library/Fonts"),
        PathBuf::from("/Library/Fonts"),
    ]
    .into_iter()
    .collect();
    if let Some(home) = home_directory() {
        directories.push(home.join("Library/Fonts"));
    }
    directories
}

pub(super) fn state_directory() -> Option<PathBuf> {
    home_directory().map(|home| home.join("Library/Application Support/alloy"))
}

pub(super) const fn generic_family_names(family: GenericFamily) -> &'static [&'static str] {
    match family {
        GenericFamily::SansSerif => &["Helvetica"],
        GenericFamily::Serif => &["Times New Roman", "Times"],
        GenericFamily::Monospace => &["Menlo"],
    }
}

pub(super) const fn host_os() -> HostOs {
    HostOs::MacOs
}

#[cfg(test)]
mod host_os_tests {
    use super::*;

    #[test]
    fn this_target_is_reported_as_macos() {
        assert_eq!(host_os(), HostOs::MacOs);
    }
}
