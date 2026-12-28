//! [`DefaultSystemFonts`] — the [`SystemFonts`] adapter for a host that is not
//! asked (issue #67).

use crate::application::ports::SystemFonts;
use crate::domain::computed::font::{FontFamily, FontFamilyList, GenericFamily};
use crate::domain::computed::style::INITIAL_FONT_SIZE;
use crate::domain::system_font::{SystemFont, SystemFontStyle};

/// Every system font is `sans-serif` at `16px`, upright and `normal`.
///
/// What [`crate::UaCascade`] uses until it is given the host's own fonts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefaultSystemFonts;

impl SystemFonts for DefaultSystemFonts {
    fn system_font(&self, _font: SystemFont) -> SystemFontStyle {
        let sans_serif = [FontFamily::Generic(GenericFamily::SansSerif)];
        SystemFontStyle::new(FontFamilyList::from_families(sans_serif), INITIAL_FONT_SIZE)
    }
}
