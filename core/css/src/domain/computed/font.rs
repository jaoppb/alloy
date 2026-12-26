//! The computed value of `font-family` (CSS Fonts L4 §2.1).
//!
//! `font-family` is a **list** — an author writes `"Helvetica Neue", Arial,
//! sans-serif` and the first installed family wins. [`crate::ComputedStyle`] is
//! cloned at every cascade step and stored per styled node, so the list is
//! shared storage: a clone copies one pointer (issue #57). Two limits, both
//! recorded in `tests/data/MANIFEST.md`:
//!
//! - at most [`FontFamilyList::CAPACITY`] families are kept, a generic past them
//!   taking the last place,
//! - a family name longer than [`FamilyName::MAXIMUM_BYTES`] is skipped.

use core::fmt;
use std::sync::Arc;

/// One of CSS's generic font families.
///
/// `cursive` / `fantasy` / `system-ui` and the rest are outside the cut — an
/// author naming one gets a [`FamilyName`] that simply will not resolve, and
/// the next family in the list is tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GenericFamily {
    /// `serif`.
    Serif,
    /// `sans-serif`.
    SansSerif,
    /// `monospace`.
    Monospace,
}

impl GenericFamily {
    /// The keyword as it appears in a stylesheet.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Serif => "serif",
            Self::SansSerif => "sans-serif",
            Self::Monospace => "monospace",
        }
    }
}

impl fmt::Display for GenericFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.keyword())
    }
}

/// A family name, `"Helvetica Neue"` or `Georgia`, in shared storage.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct FamilyName(Arc<str>);

impl FamilyName {
    /// The longest family name kept, in bytes.
    pub const MAXIMUM_BYTES: usize = 256;

    /// The name, or `None` for one longer than [`Self::MAXIMUM_BYTES`].
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        (name.len() <= Self::MAXIMUM_BYTES).then(|| Self(Arc::from(name)))
    }

    /// The stored name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The shared storage, to hand on without copying the name.
    #[must_use]
    pub const fn shared(&self) -> &Arc<str> {
        &self.0
    }
}

impl fmt::Display for FamilyName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for FamilyName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "FamilyName({:?})", self.as_str())
    }
}

/// One entry of a `font-family` list: a specific face, or a generic to hand to
/// the platform.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FontFamily {
    /// A named family — resolved against installed faces and `@font-face`.
    Named(FamilyName),
    /// A CSS generic — resolved against the platform's default for that class.
    Generic(GenericFamily),
}

impl fmt::Display for FontFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => name.fmt(formatter),
            Self::Generic(generic) => generic.fmt(formatter),
        }
    }
}

/// The computed `font-family`: an ordered, shared list. Empty means "no author
/// preference" — the provider picks its default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontFamilyList {
    entries: Option<Arc<[FontFamily]>>,
}

impl FontFamilyList {
    /// The longest fallback chain kept.
    pub const CAPACITY: usize = 32;

    /// The `initial` value: no family, i.e. defer to the provider.
    #[must_use]
    pub const fn empty() -> Self {
        Self { entries: None }
    }

    /// The first [`Self::CAPACITY`] families of `families`, in order. A generic
    /// among those past them takes the last place, so the chain still ends
    /// where its author meant it to.
    #[must_use]
    pub fn from_families(families: impl IntoIterator<Item = FontFamily>) -> Self {
        let mut families = families.into_iter();
        let mut kept: Vec<FontFamily> = families.by_ref().take(Self::CAPACITY).collect();
        let generic = families.find(|family| matches!(family, FontFamily::Generic(_)));
        if let Some((last, generic)) = kept.last_mut().zip(generic) {
            *last = generic;
        }
        Self {
            entries: (!kept.is_empty()).then(|| Arc::from(kept)),
        }
    }

    /// Every family in order, specific and generic alike.
    pub fn iter(&self) -> impl Iterator<Item = &FontFamily> + '_ {
        self.entries.iter().flat_map(|entries| entries.iter())
    }

    /// The first family, if any.
    #[must_use]
    pub fn primary(&self) -> Option<&FontFamily> {
        self.iter().next()
    }

    /// Whether the author expressed no preference.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_none()
    }
}

impl fmt::Display for FontFamilyList {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for family in self.iter() {
            if !first {
                formatter.write_str(", ")?;
            }
            family.fmt(formatter)?;
            first = false;
        }
        Ok(())
    }
}
