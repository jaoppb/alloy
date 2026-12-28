//! [`NodeRole`] — what an element is to layout beyond its computed style.
//!
//! Layout is handed only a [`crate::StyledTree`] (`PRD-007:56-60`), which
//! carries no tag name, so an element whose rendering the HTML rendering rules
//! fix outside CSS has to say so inside the aggregate. `StyledNode` already
//! carries two such tag-derived facts as their own fields (`replaced`,
//! `is_body_of_root`); `NodeRole` is the closed set an element's layout role
//! grows in, starting with a `<br>` (issue #82). A replaced element stays a
//! field of its own rather than a role: it carries what its attributes say
//! (its default size, its ratio), which a tag-only role cannot (issue #83).

use html::TagName;

use crate::domain::dom_snapshot::SnapshotNodeKind;

/// An element's role in layout, decided by its tag when the styled tree is
/// built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NodeRole {
    /// Laid out by its computed style alone.
    #[default]
    Ordinary,
    /// A `<br>`: a forced line break inside the inline formatting context
    /// (WHATWG HTML §15.3.4, `br { display-outside: newline }`).
    LineBreak,
    /// A `<wbr>`: a place a line may break, even where it may not wrap
    /// (WHATWG HTML §15.3.4, `wbr { display-outside: break-opportunity }`).
    BreakOpportunity,
    /// A text node. A flex container wraps a contiguous run of them in one
    /// anonymous item (CSS Flexbox L1 §4, issue #234).
    Text,
}

impl NodeRole {
    /// The role a node of `kind` with `tag` plays; the document, a comment and
    /// an element layout knows nothing special of are [`NodeRole::Ordinary`].
    #[must_use]
    pub(crate) const fn for_node(kind: SnapshotNodeKind, tag: Option<&TagName>) -> Self {
        match (kind, tag) {
            (SnapshotNodeKind::Text, _) => Self::Text,
            (_, Some(TagName::Br)) => Self::LineBreak,
            (_, Some(tag)) if tag.as_str().eq_ignore_ascii_case("wbr") => Self::BreakOpportunity,
            _ => Self::Ordinary,
        }
    }

    /// Whether this node is a text node.
    #[must_use]
    pub const fn is_text(self) -> bool {
        matches!(self, Self::Text)
    }

    /// Whether a line may break at this node.
    #[must_use]
    pub const fn is_break_opportunity(self) -> bool {
        matches!(self, Self::BreakOpportunity)
    }

    /// Whether this node forces a line break.
    #[must_use]
    pub const fn is_line_break(self) -> bool {
        matches!(self, Self::LineBreak)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_br_is_a_line_break() {
        let element = |tag| NodeRole::for_node(SnapshotNodeKind::Element, Some(tag));
        assert_eq!(element(&TagName::Br), NodeRole::LineBreak);
        assert_eq!(element(&TagName::Span), NodeRole::Ordinary);
        assert!(element(&TagName::new("wbr").unwrap()).is_break_opportunity());
        let comment = NodeRole::for_node(SnapshotNodeKind::Comment, None);
        assert_eq!(comment, NodeRole::Ordinary);
        let text = NodeRole::for_node(SnapshotNodeKind::Text, None);
        assert!(text.is_text() && !text.is_line_break());
        assert!(NodeRole::LineBreak.is_line_break());
        assert!(!NodeRole::Ordinary.is_line_break());
    }
}
