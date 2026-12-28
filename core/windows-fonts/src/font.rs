//! What Windows says about one of its interface fonts.

/// Which of the interface fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemFontKind {
    Caption,
    SmallCaption,
    Menu,
    Status,
    Message,
    Icon,
}

/// A `LOGFONTW`, as far as it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsFont {
    face: String,
    height: u16,
    weight: u16,
    italic: bool,
}

impl WindowsFont {
    #[must_use]
    pub const fn new(face: String, height: u16, weight: u16, italic: bool) -> Self {
        Self {
            face,
            height,
            weight,
            italic,
        }
    }

    #[must_use]
    pub fn face(&self) -> &str {
        &self.face
    }

    /// The height in pixels at 96 DPI.
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// The weight on the CSS scale; 0 when Windows leaves it to the face.
    #[must_use]
    pub const fn weight(&self) -> u16 {
        self.weight
    }

    #[must_use]
    pub const fn is_italic(&self) -> bool {
        self.italic
    }
}
