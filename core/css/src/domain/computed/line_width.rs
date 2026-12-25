//! [`LineWidth`] — the `<line-width>` keywords (CSS Backgrounds & Borders L3
//! §3.3).

use crate::domain::length::Length;

/// `thin`, `medium` or `thick`. `medium` is the initial border width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineWidth {
    Thin,
    Medium,
    Thick,
}

impl LineWidth {
    /// The keyword `name` spells, ASCII case-insensitively.
    #[must_use]
    pub fn from_keyword(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "thin" => Some(Self::Thin),
            "medium" => Some(Self::Medium),
            "thick" => Some(Self::Thick),
            _ => None,
        }
    }

    #[must_use]
    pub const fn length(self) -> Length {
        match self {
            Self::Thin => Length::Pixels(1.0),
            Self::Medium => Length::Pixels(3.0),
            Self::Thick => Length::Pixels(5.0),
        }
    }
}
