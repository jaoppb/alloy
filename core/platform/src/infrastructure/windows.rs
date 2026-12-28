//! Windows font install locations.

use std::path::PathBuf;
use std::time::Instant;

use windows_fonts::{SystemFontKind, WindowsFont};

use crate::domain::font::{FontDirectories, GenericFamily};
use crate::domain::host_os::HostOs;
use crate::domain::ui_font::{
    TextScale, UiFont, UiFontFamily, UiFontRole, UiFontSize, UiFontSlant, UiFontWeight, UiFonts,
};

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

/// The fonts of the non-client metrics and the icon title font, read at
/// 96 DPI, so their heights are CSS pixels, under the "Text size" setting.
pub(super) fn ui_fonts(_deadline: Instant) -> UiFonts {
    let scale = windows_fonts::text_scale_percent().map_or(TextScale::NONE, |percent| {
        TextScale::from_factor(f64::from(percent) / 100.0)
    });
    UiFontRole::ALL
        .into_iter()
        .filter_map(|role| {
            let font = described(&windows_fonts::system_font(kind_of(role))?)?;
            Some((role, font.scaled(scale)))
        })
        .collect()
}

const fn kind_of(role: UiFontRole) -> SystemFontKind {
    match role {
        UiFontRole::Caption => SystemFontKind::Caption,
        UiFontRole::Icon => SystemFontKind::Icon,
        UiFontRole::Menu => SystemFontKind::Menu,
        UiFontRole::MessageBox => SystemFontKind::Message,
        UiFontRole::SmallCaption => SystemFontKind::SmallCaption,
        UiFontRole::StatusBar => SystemFontKind::Status,
    }
}

fn described(font: &WindowsFont) -> Option<UiFont> {
    let family = UiFontFamily::new(font.face())?;
    let size = UiFontSize::from_pixels(f64::from(font.height()))?;
    let weight = UiFontWeight::new(font.weight()).unwrap_or(UiFontWeight::NORMAL);
    let slant = if font.is_italic() {
        UiFontSlant::Italic
    } else {
        UiFontSlant::Upright
    };
    Some(
        UiFont::new(family, size)
            .with_weight(weight)
            .with_slant(slant),
    )
}

#[cfg(test)]
mod host_os_tests {
    use super::*;

    #[test]
    fn this_target_is_reported_as_windows() {
        assert_eq!(host_os(), HostOs::Windows);
    }
}
