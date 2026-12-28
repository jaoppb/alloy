//! Windows font install locations.

use std::path::PathBuf;

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;

pub(super) fn font_directories() -> FontDirectories {
    let windows_directory =
        std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    let mut directories: FontDirectories =
        std::iter::once(windows_directory.join("Fonts")).collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        directories.push(PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
    }
    directories
}

pub(super) fn state_directory() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|directory| directory.join("alloy"))
}

pub(super) const fn generic_family_names(family: GenericFamily) -> &'static [&'static str] {
    match family {
        GenericFamily::SansSerif => &["Segoe UI", "Arial"],
        GenericFamily::Serif => &["Times New Roman"],
        GenericFamily::Monospace => &["Consolas", "Courier New"],
    }
}

pub(super) const fn host_os() -> HostOs {
    HostOs::Windows
}

#[cfg(test)]
mod host_os_tests {
    use super::*;

    #[test]
    fn this_target_is_reported_as_windows() {
        assert_eq!(host_os(), HostOs::Windows);
    }
}
