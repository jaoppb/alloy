//! Linux font install locations (Debian/Ubuntu, Arch, Fedora/GNOME layouts).

use std::path::PathBuf;
use std::time::Instant;

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;
use crate::domain::ui_font::UiFonts;
use crate::infrastructure::environment::home_directory;
use crate::infrastructure::portal;

pub(super) fn ui_fonts(deadline: Instant) -> UiFonts {
    portal::ui_fonts(deadline)
}

pub(super) fn font_directories() -> FontDirectories {
    let mut directories: FontDirectories = [
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ]
    .into_iter()
    .collect();
    if let Some(home) = home_directory() {
        directories.push(home.join(".local/share/fonts"));
        directories.push(home.join(".fonts"));
    }
    directories
}

pub(super) const fn generic_family_names(family: GenericFamily) -> &'static [&'static str] {
    match family {
        GenericFamily::SansSerif => &[
            "DejaVu Sans",
            "Ubuntu",
            "Adwaita Sans",
            "Noto Sans",
            "Liberation Sans",
        ],
        GenericFamily::Serif => &["DejaVu Serif", "Noto Serif", "Liberation Serif"],
        GenericFamily::Monospace => &[
            "DejaVu Sans Mono",
            "Adwaita Mono",
            "Noto Sans Mono",
            "Liberation Mono",
        ],
    }
}

pub(super) const fn host_os() -> HostOs {
    HostOs::Other
}

#[cfg(test)]
mod host_os_tests {
    use super::*;

    #[test]
    fn this_target_is_reported_as_other() {
        assert_eq!(host_os(), HostOs::Other);
    }
}
