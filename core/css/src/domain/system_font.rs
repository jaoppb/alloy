//! The system font keywords of the `font` shorthand (CSS Fonts 4 §2.7) and
//! what a host answers for one.

use graphics::Au;

use crate::domain::computed::font::FontFamilyList;
use crate::domain::computed::text_advance::{FontStyle, FontWeight};

/// A font the operating system uses in its own interface, named by a `font`
/// keyword.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemFont {
    /// `caption`: captioned controls.
    Caption,
    /// `icon`: icon labels.
    Icon,
    /// `menu`.
    Menu,
    /// `message-box`: dialog boxes.
    MessageBox,
    /// `small-caption`: small controls.
    SmallCaption,
    /// `status-bar`.
    StatusBar,
}

impl SystemFont {
    /// The font `keyword` names, in any ASCII case.
    #[must_use]
    pub fn from_keyword(keyword: &str) -> Option<Self> {
        match keyword.to_ascii_lowercase().as_str() {
            "caption" => Some(Self::Caption),
            "icon" => Some(Self::Icon),
            "menu" => Some(Self::Menu),
            "message-box" => Some(Self::MessageBox),
            "small-caption" => Some(Self::SmallCaption),
            "status-bar" => Some(Self::StatusBar),
            _ => None,
        }
    }
}

/// What one [`SystemFont`] looks like: the longhands a `font` keyword sets.
/// Its `line-height` is always `normal`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemFontStyle {
    family: FontFamilyList,
    size: Au,
    style: FontStyle,
    weight: FontWeight,
}

impl SystemFontStyle {
    /// An upright, `normal`-weight font of `family` at `size`.
    #[must_use]
    pub const fn new(family: FontFamilyList, size: Au) -> Self {
        Self {
            family,
            size,
            style: FontStyle::Normal,
            weight: FontWeight::NORMAL,
        }
    }

    /// The same font in `style`.
    #[must_use]
    pub fn with_style(self, style: FontStyle) -> Self {
        Self { style, ..self }
    }

    /// The same font at `weight`.
    #[must_use]
    pub fn with_weight(self, weight: FontWeight) -> Self {
        Self { weight, ..self }
    }

    #[must_use]
    pub const fn family(&self) -> &FontFamilyList {
        &self.family
    }

    #[must_use]
    pub const fn size(&self) -> Au {
        self.size
    }

    #[must_use]
    pub const fn style(&self) -> FontStyle {
        self.style
    }

    #[must_use]
    pub const fn weight(&self) -> FontWeight {
        self.weight
    }
}
