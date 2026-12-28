//! The Win32 calls. Each hands the system a buffer of this process and its true
//! size, and reads it only after the call reports success.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Graphics::Gdi::LOGFONTW;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    NONCLIENTMETRICSW, SPI_GETICONTITLELOGFONT, SPI_GETNONCLIENTMETRICS,
};

use crate::font::{SystemFontKind, WindowsFont};

/// The density at which a pixel is a CSS pixel.
const DPI: u32 = 96;

/// The interface font of `kind`, or `None` when Windows does not say.
#[must_use]
pub fn system_font(kind: SystemFontKind) -> Option<WindowsFont> {
    if kind == SystemFontKind::Icon {
        return icon_font().as_ref().and_then(described);
    }
    let metrics = non_client_metrics()?;
    described(match kind {
        SystemFontKind::Caption => &metrics.lfCaptionFont,
        SystemFontKind::SmallCaption => &metrics.lfSmCaptionFont,
        SystemFontKind::Menu => &metrics.lfMenuFont,
        SystemFontKind::Status => &metrics.lfStatusFont,
        SystemFontKind::Message | SystemFontKind::Icon => &metrics.lfMessageFont,
    })
}

fn non_client_metrics() -> Option<NONCLIENTMETRICSW> {
    // SAFETY: `NONCLIENTMETRICSW` is integers and arrays of them; all zeroes is
    // a valid value.
    let mut metrics: NONCLIENTMETRICSW = unsafe { std::mem::zeroed() };
    let size = u32::try_from(size_of::<NONCLIENTMETRICSW>()).ok()?;
    metrics.cbSize = size;
    // SAFETY: the pointer is to `metrics`, live and exclusively borrowed for
    // the call, and `size` is its size, which is all the call writes.
    let answered = unsafe {
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            size,
            (&raw mut metrics).cast(),
            0,
            DPI,
        )
    };
    (answered != 0).then_some(metrics)
}

fn icon_font() -> Option<LOGFONTW> {
    // SAFETY: `LOGFONTW` is integers and an array of them; all zeroes is a
    // valid value.
    let mut font: LOGFONTW = unsafe { std::mem::zeroed() };
    let size = u32::try_from(size_of::<LOGFONTW>()).ok()?;
    // SAFETY: as in `non_client_metrics`: a live, exclusive buffer of `size`.
    let answered = unsafe {
        SystemParametersInfoForDpi(
            SPI_GETICONTITLELOGFONT,
            size,
            (&raw mut font).cast(),
            0,
            DPI,
        )
    };
    (answered != 0).then_some(font)
}

fn described(font: &LOGFONTW) -> Option<WindowsFont> {
    let length = font.lfFaceName.iter().position(|unit| *unit == 0);
    let face = font
        .lfFaceName
        .get(..length.unwrap_or(font.lfFaceName.len()))?;
    // Negative is the character height, positive the cell height; the sign
    // alone is dropped, as other browsers do.
    let height = u16::try_from(font.lfHeight.unsigned_abs()).ok()?;
    Some(WindowsFont::new(
        String::from_utf16_lossy(face),
        height,
        u16::try_from(font.lfWeight).unwrap_or(0),
        font.lfItalic != 0,
    ))
}

/// The "Text size" accessibility setting, in percent; `None` when never set.
#[must_use]
pub fn text_scale_percent() -> Option<u32> {
    let key = wide("Software\\Microsoft\\Accessibility");
    let value = wide("TextScaleFactor");
    let mut percent: u32 = 0;
    let mut size = u32::try_from(size_of::<u32>()).ok()?;
    // SAFETY: both names are NUL-terminated and outlive the call; `percent` and
    // `size` are live and exclusive, `size` says how much `percent` holds, and
    // `RRF_RT_REG_DWORD` refuses any value of another type.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut percent).cast(),
            &raw mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(percent)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Accepts any plausible answer: the machine's settings are its own.
    #[test]
    fn every_font_is_named_and_has_a_plausible_height() {
        for kind in [
            SystemFontKind::Caption,
            SystemFontKind::SmallCaption,
            SystemFontKind::Menu,
            SystemFontKind::Status,
            SystemFontKind::Message,
            SystemFontKind::Icon,
        ] {
            let font = system_font(kind).expect("Windows names its interface fonts");
            assert!(!font.face().is_empty(), "{kind:?}");
            assert!((6..=100).contains(&font.height()), "{kind:?}: {font:?}");
        }
        assert!(text_scale_percent().is_none_or(|percent| (100..=225).contains(&percent)));
    }
}
