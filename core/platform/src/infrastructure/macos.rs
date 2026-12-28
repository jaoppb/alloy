//! macOS font install locations.

use std::path::PathBuf;
use std::time::Instant;

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSFont;

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;
use crate::domain::ui_font::{UiFont, UiFontFamily, UiFontRole, UiFontSize, UiFonts};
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

/// `AppKit`'s font for each role. It answers in process, so there is nothing
/// to give up on; its points are CSS pixels.
pub(super) fn ui_fonts(_deadline: Instant) -> UiFonts {
    autoreleasepool(|_| {
        UiFontRole::ALL
            .into_iter()
            .filter_map(|role| Some((role, described(&appkit_font(role))?)))
            .collect()
    })
}

/// A size of zero asks `AppKit` for the role's own size.
fn appkit_font(role: UiFontRole) -> objc2::rc::Retained<NSFont> {
    match role {
        UiFontRole::Caption => NSFont::systemFontOfSize(NSFont::systemFontSize()),
        UiFontRole::Menu => NSFont::menuFontOfSize(0.0),
        UiFontRole::MessageBox => NSFont::messageFontOfSize(0.0),
        UiFontRole::SmallCaption => NSFont::systemFontOfSize(NSFont::smallSystemFontSize()),
        UiFontRole::Icon | UiFontRole::StatusBar => {
            NSFont::labelFontOfSize(NSFont::labelFontSize())
        }
    }
}

/// The family is often a hidden one (`.AppleSystemUIFont`), which the page's
/// font list follows with `sans-serif`.
fn described(font: &NSFont) -> Option<UiFont> {
    let family = UiFontFamily::new(&font.familyName()?.to_string())?;
    let size = UiFontSize::from_pixels(font.pointSize())?;
    Some(UiFont::new(family, size))
}

#[cfg(test)]
mod ui_font_tests {
    use super::*;

    /// Accepts any plausible answer from `AppKit`.
    #[test]
    fn every_role_has_a_named_font_of_a_plausible_size() {
        let fonts = ui_fonts(Instant::now());

        for role in UiFontRole::ALL {
            let font = fonts.get(role).expect("AppKit names a font for every role");
            assert!(
                (6.0..=30.0).contains(&font.size().pixels()),
                "{role:?}: {font:?}"
            );
        }
    }
}
