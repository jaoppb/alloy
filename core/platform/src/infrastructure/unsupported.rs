//! Any target without a known font layout: no directories, no candidates.
//! Fonts then resolve to "unavailable" and the caller falls back, exactly as
//! on a font-less Linux CI image.

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;

pub(super) const fn font_directories() -> FontDirectories {
    FontDirectories::new()
}

pub(super) const fn generic_family_names(family: GenericFamily) -> &'static [&'static str] {
    let _ = family;
    &[]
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

pub(super) fn ui_fonts(_deadline: std::time::Instant) -> crate::domain::ui_font::UiFonts {
    crate::domain::ui_font::UiFonts::default()
}
