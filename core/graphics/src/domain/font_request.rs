//! [`FontRequest`] — what text asks a font provider for: the families it
//! accepts in order, a weight and a slant (CSS Fonts L4 §5).

use std::sync::Arc;

pub use platform::GenericFamily;

/// A face's weight, `1` to `1000`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FaceWeight(u16);

impl FaceWeight {
    /// `normal`.
    pub const NORMAL: Self = Self(400);

    /// `weight` held within `1..=1000`.
    #[must_use]
    pub const fn new(weight: u16) -> Self {
        match weight {
            0 => Self(1),
            1..=1000 => Self(weight),
            _ => Self(1000),
        }
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl Default for FaceWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// How a face leans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FaceSlant {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// One family text accepts.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RequestedFamily {
    /// An installed family, by name, without regard to letter case.
    Named(Arc<str>),
    /// Whatever the host has for a CSS generic.
    Generic(GenericFamily),
}

/// The families, weight and slant of one piece of text. Cloning it copies a
/// pointer, so providers can remember answers by request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontRequest {
    families: Arc<[RequestedFamily]>,
    weight: FaceWeight,
    slant: FaceSlant,
}

impl FontRequest {
    /// Upright, normal-weight text of `families`, in order of preference.
    #[must_use]
    pub fn new(families: impl IntoIterator<Item = RequestedFamily>) -> Self {
        Self {
            families: families.into_iter().collect(),
            weight: FaceWeight::NORMAL,
            slant: FaceSlant::Normal,
        }
    }

    /// Upright, normal-weight text of one generic family.
    #[must_use]
    pub fn generic(family: GenericFamily) -> Self {
        Self::new([RequestedFamily::Generic(family)])
    }

    #[must_use]
    pub fn with_weight(self, weight: FaceWeight) -> Self {
        Self { weight, ..self }
    }

    #[must_use]
    pub fn with_slant(self, slant: FaceSlant) -> Self {
        Self { slant, ..self }
    }

    pub fn families(&self) -> impl Iterator<Item = &RequestedFamily> + '_ {
        self.families.iter()
    }

    #[must_use]
    pub const fn weight(&self) -> FaceWeight {
        self.weight
    }

    #[must_use]
    pub const fn slant(&self) -> FaceSlant {
        self.slant
    }
}
