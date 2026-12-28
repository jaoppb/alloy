//! Linux font install locations (Debian/Ubuntu, Arch, Fedora/GNOME layouts).

use std::ffi::OsString;
use std::path::PathBuf;

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;
use crate::infrastructure::environment::home_directory;

pub(super) fn state_directory() -> Option<PathBuf> {
    state_under(std::env::var_os("XDG_STATE_HOME"), home_directory())
}

/// `value` as a directory, if it is an absolute path: a relative one is to be
/// ignored (XDG Base Directory).
fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

fn state_under(state: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    absolute(state)
        .or_else(|| home.map(|home| home.join(".local/state")))
        .map(|directory| directory.join("alloy"))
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

#[cfg(test)]
mod state_directory_tests {
    use super::*;

    #[test]
    fn the_state_home_wins_only_when_it_is_absolute() {
        let home = Some(PathBuf::from("/somewhere"));
        let default = Some(PathBuf::from("/somewhere/.local/state/alloy"));

        assert_eq!(
            state_under(Some("/state".into()), home.clone()),
            Some(PathBuf::from("/state/alloy"))
        );
        assert_eq!(state_under(Some("state".into()), home.clone()), default);
        assert_eq!(state_under(Some("".into()), home), default);
        assert_eq!(state_under(None, None), None);
    }
}
