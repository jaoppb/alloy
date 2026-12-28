//! [`StyleSheetSet`] — parsed, ordered rules with an [`Origin`]
//! (`PRD-007:37-38`).
//!
//! B0 held a rule as selector *text* plus raw string declarations and said the
//! shape would survive B1. It has: the aggregate is still "ordered rules tagged
//! with an origin". What changed is what a rule carries — a parsed
//! [`SelectorList`], a [`DeclarationBlock`] of validated [`Declaration`]s, and
//! the [`MediaQuery`] gating it — plus two additions the document-level parser
//! needs: the per-node `style=` blocks ([`InlineStyles`]) and the
//! [`ParseNotes`] recording everything the parser recovered from.
//! [`crate::PORT_SCHEMA_VERSION`] is bumped to 2 for exactly this
//! (`ADR-0011` item 3).

use std::sync::Arc;

use core::fmt;

use crate::domain::declaration::{DeclarationBlock, Importance};
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::media::MediaQuery;
use crate::domain::parse_notes::{ParseNote, ParseNotes};
use crate::domain::selector::SelectorList;
use crate::domain::viewport::ViewportConstraints;

/// Which stylesheet a rule came from. The cascade orders origins
/// UA < User < Author (`PRD-007:38`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Origin {
    /// The user-agent stylesheet.
    UserAgent,
    /// The user's stylesheet.
    User,
    /// The document author's stylesheets and `style=` attributes.
    Author,
}

/// Twice the origin count, minus one: the smallest base that lets
/// [`Origin::cascade_precedence`] mirror the normal order (`0..=2`) into a
/// disjoint, reversed `!important` band (`3..=5`) with plain subtraction.
const IMPORTANT_PRECEDENCE_BASE: u8 = 5;

impl Origin {
    /// The cascade precedence of this origin: lower sorts first (weaker).
    #[must_use]
    pub const fn precedence(self) -> u8 {
        match self {
            Self::UserAgent => 0,
            Self::User => 1,
            Self::Author => 2,
        }
    }

    /// The cascade precedence of this origin **with** `!important` folded in
    /// (CSS Cascade L4 §4.2, `plano:435-443`). A normal declaration orders by
    /// [`Self::precedence`] alone; `!important` reverses the origin order
    /// entirely, so a user-agent `!important` declaration outranks every
    /// other layer, including an author `!important` one.
    ///
    /// `User` has no source in this workspace yet, but the arithmetic already
    /// gives it the right rank (between `UserAgent` and `Author` in both
    /// bands) the day one exists — no rewrite needed here.
    #[must_use]
    pub const fn cascade_precedence(self, importance: Importance) -> u8 {
        match importance {
            Importance::Normal => self.precedence(),
            Importance::Important => IMPORTANT_PRECEDENCE_BASE.saturating_sub(self.precedence()),
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::UserAgent => "user-agent",
            Self::User => "user",
            Self::Author => "author",
        }
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// One rule: the selectors that choose its subjects, the declarations it
/// applies, and the `@media` conditions gating it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StyleRule {
    selectors: SelectorList,
    declarations: DeclarationBlock,
    media: MediaQuery,
}

impl StyleRule {
    /// An unconditional rule — one written outside every `@media` block.
    #[must_use]
    pub const fn new(selectors: SelectorList, declarations: DeclarationBlock) -> Self {
        Self {
            selectors,
            declarations,
            media: MediaQuery::always(),
        }
    }

    /// The same rule, gated on `media`.
    #[must_use]
    pub fn with_media(mut self, media: MediaQuery) -> Self {
        self.media = media;
        self
    }

    /// Combines `media` into this rule's existing media conditions.
    pub fn apply_media(&mut self, media: &MediaQuery) {
        self.media = self.media.and(media);
    }

    #[must_use]
    pub const fn selectors(&self) -> &SelectorList {
        &self.selectors
    }

    #[must_use]
    pub const fn declarations(&self) -> &DeclarationBlock {
        &self.declarations
    }

    #[must_use]
    pub const fn media(&self) -> &MediaQuery {
        &self.media
    }
}

impl fmt::Display for StyleRule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {{ {} }}", self.selectors, self.declarations)
    }
}

/// A rule tagged with the origin it came from. Sets composed from other sets
/// share their rules instead of copying them.
#[derive(Clone, Debug, PartialEq)]
struct OriginRule {
    origin: Origin,
    rule: Arc<StyleRule>,
}

/// The `style=` block of each element that has one, keyed by the snapshot node
/// it belongs to. A first-class collection — no public `Vec`.
///
/// Inline declarations are author-origin and outrank every author rule
/// (CSS Cascade L4 §6.4.3), which is why they travel beside the rule list
/// rather than inside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineStyles {
    blocks: Vec<(SnapshotId, DeclarationBlock)>,
}

impl InlineStyles {
    #[must_use]
    pub const fn new() -> Self {
        Self { blocks: Vec::new() }
    }

    pub fn push(&mut self, node: SnapshotId, block: DeclarationBlock) {
        self.blocks.push((node, block));
    }

    /// The block for `node`, or `None`.
    #[must_use]
    pub fn get(&self, node: SnapshotId) -> Option<&DeclarationBlock> {
        self.blocks
            .iter()
            .find(|(candidate, _)| *candidate == node)
            .map(|(_, block)| block)
    }

    pub fn iter(&self) -> impl Iterator<Item = (SnapshotId, &DeclarationBlock)> + '_ {
        self.blocks.iter().map(|(node, block)| (*node, block))
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.blocks.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

/// Every rule that could apply to a document, in cascade order.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct StyleSheetSet {
    rules: Vec<OriginRule>,
    presentational: InlineStyles,
    inline: InlineStyles,
    notes: ParseNotes,
}

impl StyleSheetSet {
    /// An empty set — no rule, no inline block, no note.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rules: Vec::new(),
            presentational: InlineStyles::new(),
            inline: InlineStyles::new(),
            notes: ParseNotes::new(),
        }
    }

    /// Appends a rule for `origin`.
    pub fn push_rule(&mut self, origin: Origin, rule: StyleRule) {
        let rule = Arc::new(rule);
        self.rules.push(OriginRule { origin, rule });
    }

    /// Records the presentational hint block of one element.
    pub fn push_presentational_hint(&mut self, node: SnapshotId, block: DeclarationBlock) {
        self.presentational.push(node, block);
    }

    /// Records the `style=` block of one element.
    pub fn push_inline(&mut self, node: SnapshotId, block: DeclarationBlock) {
        self.inline.push(node, block);
    }

    /// Records something the parser recovered from.
    pub fn push_note(&mut self, note: ParseNote) {
        self.notes.push(note);
    }

    /// Appends every rule, inline block and note of `other`, preserving both
    /// source orders — how a document's several `<style>` elements become one
    /// set.
    pub fn absorb(&mut self, other: Self) {
        self.rules.extend(other.rules);
        for (node, block) in other.presentational.iter() {
            self.presentational.push(node, block.clone());
        }
        for (node, block) in other.inline.iter() {
            self.inline.push(node, block.clone());
        }
        self.notes.absorb(other.notes);
    }

    pub fn rules(&self) -> impl Iterator<Item = (Origin, &StyleRule)> + '_ {
        self.rules
            .iter()
            .map(|entry| (entry.origin, entry.rule.as_ref()))
    }

    /// The presentational hint block of `node`, or `None`.
    #[must_use]
    pub fn presentational_of(&self, node: SnapshotId) -> Option<&DeclarationBlock> {
        self.presentational.get(node)
    }

    #[must_use]
    pub const fn presentational(&self) -> &InlineStyles {
        &self.presentational
    }

    /// The `style=` block of `node`, or `None`.
    #[must_use]
    pub fn inline_of(&self, node: SnapshotId) -> Option<&DeclarationBlock> {
        self.inline.get(node)
    }

    #[must_use]
    pub const fn inline(&self) -> &InlineStyles {
        &self.inline
    }

    #[must_use]
    pub const fn notes(&self) -> &ParseNotes {
        &self.notes
    }

    /// The same set with every `@media` rule resolved against `constraints`:
    /// a rule whose conditions hold survives **unconditionally**, a rule whose
    /// conditions fail is dropped.
    ///
    /// This is the producer-side step `PRD-007:56-60` forces —
    /// [`crate::CascadeResolver::resolve`] receives no viewport, so a resolver
    /// cannot evaluate a media query and skips any rule still carrying one.
    #[must_use]
    pub fn matching_viewport(&self, constraints: &ViewportConstraints) -> Self {
        let rules = self
            .rules
            .iter()
            .filter(|entry| entry.rule.media.matches(constraints))
            .map(unconditional);
        Self {
            rules: rules.collect(),
            presentational: self.presentational.clone(),
            inline: self.inline.clone(),
            notes: self.notes.clone(),
        }
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.rules.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Constrains every rule in the set by `media`.
    pub fn apply_media(&mut self, media: &MediaQuery) {
        if media.is_always() {
            return;
        }
        for entry in &mut self.rules {
            Arc::make_mut(&mut entry.rule).apply_media(media);
        }
    }
}

/// The same origin-tagged rule with its media conditions discharged.
fn unconditional(entry: &OriginRule) -> OriginRule {
    OriginRule {
        origin: entry.origin,
        rule: Arc::new(StyleRule::new(
            entry.rule.selectors.clone(),
            entry.rule.declarations.clone(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::length::Length;
    use crate::domain::media::{MediaCondition, MediaFeature};
    use graphics::Au;

    #[test]
    fn a_set_absorbed_from_a_clone_shares_its_rules() {
        let mut source = StyleSheetSet::new();
        source.push_rule(
            Origin::Author,
            StyleRule::new(SelectorList::default(), DeclarationBlock::default()),
        );
        let mut composed = StyleSheetSet::new();

        composed.absorb(source.clone());

        let shared = source.rules().zip(composed.rules());
        assert!(shared.map(|(a, b)| std::ptr::eq(a.1, b.1)).eq([true]));
    }

    fn px(pixels: i32) -> Au {
        Au::from_whole_px(pixels).unwrap()
    }

    #[test]
    fn apply_media_filters_via_matching_viewport() {
        let mut sheets = StyleSheetSet::new();
        let rule = StyleRule::new(
            crate::domain::selector::SelectorList::new(),
            crate::domain::declaration::DeclarationBlock::new(),
        );
        sheets.push_rule(Origin::Author, rule);

        let condition = MediaCondition::new(MediaFeature::MinWidth, Length::pixels(300.0));
        let mut query = MediaQuery::always();
        query.push(condition);

        sheets.apply_media(&query);

        let constraints_400 = ViewportConstraints::new(px(400), px(200));
        let constraints_200 = ViewportConstraints::new(px(200), px(200));

        assert_eq!(sheets.matching_viewport(&constraints_400).len(), 1);
        assert_eq!(sheets.matching_viewport(&constraints_200).len(), 0);

        let mut never_sheets = StyleSheetSet::new();
        never_sheets.push_rule(
            Origin::Author,
            StyleRule::new(
                crate::domain::selector::SelectorList::new(),
                crate::domain::declaration::DeclarationBlock::new(),
            ),
        );
        never_sheets.apply_media(&MediaQuery::never());
        assert_eq!(never_sheets.matching_viewport(&constraints_400).len(), 0);
    }
}
