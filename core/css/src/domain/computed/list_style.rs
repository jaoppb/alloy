//! `list-style-type` and `list-style-position` (CSS Lists L3 §3, issue #71).

use std::sync::Arc;

/// What the marker of a list item is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ListStyleType {
    /// No marker.
    None,
    /// A filled circle — the `initial` value.
    #[default]
    Disc,
    /// A hollow circle.
    Circle,
    /// A filled square.
    Square,
    /// A triangle pointing at the content a `<details>` hides.
    DisclosureClosed,
    /// A triangle pointing down, at the content an open `<details>` shows.
    DisclosureOpen,
    /// `1.`, `2.`, `3.` — also what an unknown counter style shows.
    Decimal,
    /// `01.`, `02.`, `03.`.
    DecimalLeadingZero,
    /// `a.`, `b.`, `c.`.
    LowerAlpha,
    /// `A.`, `B.`, `C.`.
    UpperAlpha,
    /// `i.`, `ii.`, `iii.`.
    LowerRoman,
    /// `I.`, `II.`, `III.`.
    UpperRoman,
    /// `α.`, `β.`, `γ.`.
    LowerGreek,
    /// The author's own text, shown for every item.
    Text(Arc<str>),
}

impl ListStyleType {
    /// The style a counter-style identifier names. One this engine does not
    /// know is `decimal` (CSS Counter Styles L3 §7); `None` for the CSS-wide
    /// keywords, which name no counter style at all.
    #[must_use]
    pub fn from_identifier(identifier: &str) -> Option<Self> {
        let style = match identifier.to_ascii_lowercase().as_str() {
            "initial" | "inherit" | "unset" | "revert" | "revert-layer" | "default" => return None,
            "none" => Self::None,
            "disc" => Self::Disc,
            "circle" => Self::Circle,
            "square" => Self::Square,
            "disclosure-closed" => Self::DisclosureClosed,
            "disclosure-open" => Self::DisclosureOpen,
            "decimal-leading-zero" => Self::DecimalLeadingZero,
            "lower-alpha" | "lower-latin" => Self::LowerAlpha,
            "upper-alpha" | "upper-latin" => Self::UpperAlpha,
            "lower-roman" => Self::LowerRoman,
            "upper-roman" => Self::UpperRoman,
            "lower-greek" => Self::LowerGreek,
            _ => Self::Decimal,
        };
        Some(style)
    }
}

/// Where the marker sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ListStylePosition {
    /// Beside the item's principal box — the `initial` value.
    #[default]
    Outside,
    /// The first inline content of the item.
    Inside,
}

/// The inherited list properties of one element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListStyle {
    kind: ListStyleType,
    position: ListStylePosition,
}

impl ListStyle {
    /// `disc outside`.
    #[must_use]
    pub const fn initial() -> Self {
        Self::new(ListStyleType::Disc, ListStylePosition::Outside)
    }

    #[must_use]
    pub const fn new(kind: ListStyleType, position: ListStylePosition) -> Self {
        Self { kind, position }
    }

    #[must_use]
    pub fn with_kind(self, kind: ListStyleType) -> Self {
        Self { kind, ..self }
    }

    #[must_use]
    pub fn with_position(self, position: ListStylePosition) -> Self {
        Self { position, ..self }
    }

    #[must_use]
    pub const fn kind(&self) -> &ListStyleType {
        &self.kind
    }

    #[must_use]
    pub const fn position(&self) -> ListStylePosition {
        self.position
    }
}
