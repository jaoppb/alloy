//! The fonts an operating system uses in its own interface (issue #67).

use std::collections::BTreeMap;

/// What a system font is for. The roles are the system font keywords of CSS
/// Fonts 4 §2.7, which Windows and macOS each answer with a font of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiFontRole {
    /// Captioned controls, and window titles.
    Caption,
    /// Icon labels.
    Icon,
    /// Menus.
    Menu,
    /// Dialog boxes.
    MessageBox,
    /// Small controls.
    SmallCaption,
    /// Status bars.
    StatusBar,
}

impl UiFontRole {
    /// Every role.
    pub const ALL: [Self; 6] = [
        Self::Caption,
        Self::Icon,
        Self::Menu,
        Self::MessageBox,
        Self::SmallCaption,
        Self::StatusBar,
    ];
}

/// A family name as the operating system reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiFontFamily(String);

impl UiFontFamily {
    /// The longest name accepted, in bytes.
    pub const MAXIMUM_BYTES: usize = 256;

    /// `name` without surrounding spaces, or `None` when nothing is left, it
    /// is too long, or it holds a control character.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let name = name.trim();
        let usable = !name.is_empty()
            && name.len() <= Self::MAXIMUM_BYTES
            && !name.chars().any(char::is_control);
        usable.then(|| Self(name.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A font size in CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct UiFontSize(f64);

impl UiFontSize {
    const SMALLEST: f64 = 1.0;
    const LARGEST: f64 = 200.0;

    /// `pixels`, or `None` outside 1 to 200.
    #[must_use]
    pub fn from_pixels(pixels: f64) -> Option<Self> {
        (Self::SMALLEST..=Self::LARGEST)
            .contains(&pixels)
            .then_some(Self(pixels))
    }

    #[must_use]
    pub const fn pixels(self) -> f64 {
        self.0
    }

    /// This size multiplied by `scale`, unchanged if that leaves the range.
    #[must_use]
    pub fn scaled(self, scale: TextScale) -> Self {
        Self::from_pixels(self.0 * scale.0).unwrap_or(self)
    }
}

/// The desktop's text size setting, as a factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextScale(f64);

impl TextScale {
    /// Text at its own size.
    pub const NONE: Self = Self(1.0);

    /// `factor`, or no scaling when it is not between 0.5 and 3.
    #[must_use]
    pub fn from_factor(factor: f64) -> Self {
        if (0.5..=3.0).contains(&factor) {
            return Self(factor);
        }
        Self::NONE
    }
}

/// A font weight on the CSS scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiFontWeight(u16);

impl UiFontWeight {
    pub const NORMAL: Self = Self(400);

    /// `weight`, or `None` outside 1 to 1000.
    #[must_use]
    pub fn new(weight: u16) -> Option<Self> {
        (1..=1000).contains(&weight).then_some(Self(weight))
    }

    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

/// Whether a font leans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFontSlant {
    #[default]
    Upright,
    Italic,
}

/// One font of the operating system's interface.
#[derive(Clone, Debug, PartialEq)]
pub struct UiFont {
    family: UiFontFamily,
    size: UiFontSize,
    weight: UiFontWeight,
    slant: UiFontSlant,
}

impl UiFont {
    /// An upright, normal-weight font.
    #[must_use]
    pub const fn new(family: UiFontFamily, size: UiFontSize) -> Self {
        Self {
            family,
            size,
            weight: UiFontWeight::NORMAL,
            slant: UiFontSlant::Upright,
        }
    }

    #[must_use]
    pub fn with_weight(self, weight: UiFontWeight) -> Self {
        Self { weight, ..self }
    }

    #[must_use]
    pub fn with_slant(self, slant: UiFontSlant) -> Self {
        Self { slant, ..self }
    }

    /// The same font under the text size setting `scale`.
    #[must_use]
    pub fn scaled(self, scale: TextScale) -> Self {
        let size = self.size.scaled(scale);
        Self { size, ..self }
    }

    #[must_use]
    pub const fn family(&self) -> &UiFontFamily {
        &self.family
    }

    #[must_use]
    pub const fn size(&self) -> UiFontSize {
        self.size
    }

    #[must_use]
    pub const fn weight(&self) -> UiFontWeight {
        self.weight
    }

    #[must_use]
    pub const fn slant(&self) -> UiFontSlant {
        self.slant
    }
}

/// The fonts a host named, by role. A role it did not answer is absent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiFonts(BTreeMap<UiFontRole, UiFont>);

impl UiFonts {
    /// `font` for every role, as desktops with one interface font have it.
    #[must_use]
    pub fn uniform(font: &UiFont) -> Self {
        UiFontRole::ALL
            .into_iter()
            .map(|role| (role, font.clone()))
            .collect()
    }

    #[must_use]
    pub fn get(&self, role: UiFontRole) -> Option<&UiFont> {
        self.0.get(&role)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(UiFontRole, UiFont)> for UiFonts {
    fn from_iter<I: IntoIterator<Item = (UiFontRole, UiFont)>>(fonts: I) -> Self {
        Self(fonts.into_iter().collect())
    }
}
