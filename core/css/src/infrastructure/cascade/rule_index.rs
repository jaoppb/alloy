//! [`IndexedSheets`] — a [`StyleSheetSet`] with its rules filed by what each
//! selector's subject requires, so a node is only matched against the selectors
//! that could select it (#210).
//!
//! Each complex selector of each rule is filed **once**, under its rightmost
//! compound's first id, else its first class, else its tag, else in the
//! universal bucket. A node can only satisfy that compound if it carries the
//! key, so looking up its id, its class names and its tag, plus the universal
//! bucket, misses no selector that could match. Keys compare exactly, as
//! [`matches`] does.
//!
//! Building is one pass over the selectors. A lookup reads each bucket at most
//! once, so a `class` attribute repeating one name cannot multiply the
//! candidates.

use std::collections::HashMap;

use crate::application::matching::matches;
use crate::domain::dom_snapshot::{DomSnapshot, NodeRef, SnapshotNodeKind};
use crate::domain::selector::{ComplexSelector, TypeSelector};
use crate::domain::specificity::Specificity;
use crate::domain::stylesheet_set::{Origin, StyleRule, StyleSheetSet};

/// One selector of one rule.
#[derive(Clone, Copy)]
struct Entry<'sheets> {
    order: usize,
    origin: Origin,
    rule: &'sheets StyleRule,
    selector: &'sheets ComplexSelector,
}

/// What a node must carry for a selector to have any chance of selecting it.
enum Key<'sheets> {
    Id(&'sheets str),
    Class(&'sheets str),
    Tag(&'sheets str),
    Universal,
}

impl<'sheets> Key<'sheets> {
    /// The key of `selector`'s subject, or `None` for a selector with no step,
    /// which selects nothing.
    fn of(selector: &'sheets ComplexSelector) -> Option<Self> {
        let subject = selector.step(selector.subject_index()?)?.compound();
        if let Some(id) = subject.ids().iter().next() {
            return Some(Self::Id(id.as_str()));
        }
        if let Some(class) = subject.classes().iter().next() {
            return Some(Self::Class(class.as_str()));
        }
        match subject.type_selector() {
            TypeSelector::Named(name) => Some(Self::Tag(name.as_str())),
            TypeSelector::Universal => Some(Self::Universal),
        }
    }
}

type Buckets<'sheets> = HashMap<&'sheets str, Vec<Entry<'sheets>>>;

#[derive(Default)]
struct RuleIndex<'sheets> {
    ids: Buckets<'sheets>,
    classes: Buckets<'sheets>,
    tags: Buckets<'sheets>,
    universal: Vec<Entry<'sheets>>,
}

impl<'sheets> RuleIndex<'sheets> {
    fn file(&mut self, entry: Entry<'sheets>) {
        let Some(key) = Key::of(entry.selector) else {
            return;
        };
        let bucket = match key {
            Key::Id(name) => self.ids.entry(name).or_default(),
            Key::Class(name) => self.classes.entry(name).or_default(),
            Key::Tag(name) => self.tags.entry(name).or_default(),
            Key::Universal => &mut self.universal,
        };
        bucket.push(entry);
    }

    /// Every entry filed under a key `node` carries, each one once. Only an
    /// element is ever selected.
    fn candidates(&self, node: NodeRef<'_>) -> Vec<Entry<'sheets>> {
        if node.kind() != SnapshotNodeKind::Element {
            return Vec::new();
        }
        let id = node
            .attribute(html::AttributeName::id().as_str())
            .and_then(|name| self.ids.get(name));
        let classes = class_names(node)
            .into_iter()
            .filter_map(|name| self.classes.get(name));
        let tag = node.tag_str().and_then(|name| self.tags.get(name));
        id.into_iter()
            .chain(classes)
            .chain(tag)
            .chain([&self.universal])
            .flatten()
            .copied()
            .collect()
    }
}

/// The distinct names of `node`'s `class` attribute.
fn class_names(node: NodeRef<'_>) -> Vec<&str> {
    let list = node
        .attribute(html::AttributeName::class().as_str())
        .unwrap_or_default();
    let mut names: Vec<&str> = list.split_whitespace().collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// A rule that selects a node, with what orders its declarations.
pub struct MatchedRule<'sheets> {
    /// The rule's position among all the rules of its set.
    pub order: usize,
    pub origin: Origin,
    pub rule: &'sheets StyleRule,
    /// The strongest specificity among the rule's selectors that match.
    pub specificity: Specificity,
}

/// A [`StyleSheetSet`] and the index over its rules.
pub struct IndexedSheets<'sheets> {
    sheets: &'sheets StyleSheetSet,
    index: RuleIndex<'sheets>,
}

impl<'sheets> IndexedSheets<'sheets> {
    /// Indexes every rule of `sheets` that carries no `@media` condition.
    ///
    /// A resolver receives no viewport (`PRD-007:56-60`, frozen at I3), so
    /// leaving a conditional rule out is the only safe reading of an
    /// unevaluated condition. The producer discharges them first with
    /// [`StyleSheetSet::matching_viewport`].
    #[must_use]
    pub fn new(sheets: &'sheets StyleSheetSet) -> Self {
        let mut index = RuleIndex::default();
        sheets
            .rules()
            .enumerate()
            .filter(|(_, (_, rule))| rule.media().is_always())
            .flat_map(|(order, (origin, rule))| entries(order, origin, rule))
            .for_each(|entry| index.file(entry));
        Self { sheets, index }
    }

    #[must_use]
    pub const fn sheets(&self) -> &'sheets StyleSheetSet {
        self.sheets
    }

    /// The rules that select `node`, in source order. `observe` is told every
    /// selector matched against it — the seam the counting test reads.
    pub fn matched_rules(
        &self,
        node: NodeRef<'_>,
        snapshot: &DomSnapshot,
        mut observe: impl FnMut(&ComplexSelector),
    ) -> Vec<MatchedRule<'sheets>> {
        let mut candidates = self.index.candidates(node);
        // Brings the selectors of one rule back together.
        candidates.sort_unstable_by_key(|entry| entry.order);
        candidates
            .chunk_by(|left, right| left.order == right.order)
            .filter_map(|members| strongest(members, node, snapshot, &mut observe))
            .collect()
    }
}

fn entries(order: usize, origin: Origin, rule: &StyleRule) -> impl Iterator<Item = Entry<'_>> {
    rule.selectors().iter().map(move |selector| Entry {
        order,
        origin,
        rule,
        selector,
    })
}

/// The one rule `members` belong to, weighted by the strongest of them that
/// matches `node`, or `None` when none does.
fn strongest<'sheets>(
    members: &[Entry<'sheets>],
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
    observe: &mut impl FnMut(&ComplexSelector),
) -> Option<MatchedRule<'sheets>> {
    let specificity = members
        .iter()
        .map(|entry| entry.selector)
        .inspect(|selector| observe(selector))
        .filter(|selector| matches(selector, node, snapshot))
        .map(ComplexSelector::specificity)
        .max()?;
    members.first().map(|entry| MatchedRule {
        order: entry.order,
        origin: entry.origin,
        rule: entry.rule,
        specificity,
    })
}

#[cfg(test)]
mod tests;
