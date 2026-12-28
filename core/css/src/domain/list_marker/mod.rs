//! List markers (CSS Lists L3 §3, issue #71): what each list item's marker is,
//! as a node the styled tree makes up.

mod counter_text;
mod ordinal;

use crate::domain::computed::list_style::ListStyleType;

pub(crate) use counter_text::counter_text;
pub(crate) use ordinal::{ItemFacts, number_items};

/// A marker drawn as a shape, so that it looks the same whatever fonts the
/// machine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MarkerShape {
    Disc,
    Circle,
    Square,
    DisclosureClosed,
    DisclosureOpen,
}

/// What a marker node shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MarkerKind {
    /// A shape, sized from the marker's font.
    Shape(MarkerShape),
    /// The node's own text, laid out like any other.
    Text,
}

impl MarkerKind {
    /// The marker of a list item styled `style`, or `None` when it has none.
    pub(crate) const fn of(style: &ListStyleType) -> Option<Self> {
        let shape = match style {
            ListStyleType::None => return None,
            ListStyleType::Disc => MarkerShape::Disc,
            ListStyleType::Circle => MarkerShape::Circle,
            ListStyleType::Square => MarkerShape::Square,
            ListStyleType::DisclosureClosed => MarkerShape::DisclosureClosed,
            ListStyleType::DisclosureOpen => MarkerShape::DisclosureOpen,
            _ => return Some(Self::Text),
        };
        Some(Self::Shape(shape))
    }
}
