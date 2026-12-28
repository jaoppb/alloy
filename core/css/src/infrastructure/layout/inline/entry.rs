//! [`Entry`] — one thing an inline run holds, as the walk of its boxes met it.

use super::breaking::Rules;
use super::piece::Piece;
use super::segment::Setting;
use crate::domain::computed::inline_style::WhiteSpace;
use crate::domain::computed::text_advance::TextTransform;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::language::Language;

pub(super) enum Entry {
    Text(TextEntry),
    /// A laid-out or measured atomic inline, with the rules of the nearest
    /// element holding it and the content before it.
    Atom(Piece, Rules),
    /// Where an inline box with no content sits.
    Mark(Piece),
    /// A `<wbr>`, which sits on its line as a mark does.
    Opportunity(Piece),
    /// A `<br>`.
    Break(SnapshotId, Setting),
}

/// The character data of one node.
pub(super) struct TextEntry {
    pub(super) node: SnapshotId,
    pub(super) setting: Setting,
    pub(super) white_space: WhiteSpace,
    pub(super) transform: TextTransform,
    pub(super) language: Option<Language>,
    /// The node's own rules, for breaks inside its text.
    pub(super) rules: Rules,
    /// The rules of the nearest element holding the node and the content
    /// before it, for a break where it starts.
    pub(super) shared: Rules,
}
