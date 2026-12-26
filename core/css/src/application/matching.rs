//! [`matches`] — does one parsed selector select one snapshot node?
//!
//! Right to left, never recursive. The rightmost
//! [`SelectorStep`](crate::domain::selector::SelectorStep) is the
//! **subject**: the element a match is about. It is tested first, and only if it
//! holds does the walk look leftward — which is why a page-wide sheet costs one
//! compound test per node instead of one subtree walk per rule.
//!
//! The leftward walk backtracks **greedily** (issue #164), as Servo and Blink
//! do. It takes the nearest candidate for each step and, on a failure, only ever
//! returns to the latest `~` choice or the latest descendant choice. Older ones
//! can be dropped because a farther candidate reaches only a subset of what the
//! nearest one does: once a `~` choice runs out of siblings only a higher
//! ancestor can help, and once a descendant choice runs out of ancestors nothing
//! can. So one [`Walk`]
//! tests each (step, node) pair at most once — `O(steps * nodes)` rather than
//! one test per path through the tree — and a selector a thousand combinators
//! deep costs two restart points, not a stack.
//!
//! `:hover` / `:active` / `:focus` parse, weigh towards specificity, and never
//! match: a [`DomSnapshot`] projects elements, attributes and tree shape
//! (`PRD-007:35-36`), not interaction state, which the engine does not have
//! until the window and event phases.

use crate::domain::dom_snapshot::{DomSnapshot, NodeRef, SnapshotId, SnapshotNodeKind};
use crate::domain::selector::compound::{AttributeSelectors, IdentifierList, PseudoClasses};
use crate::domain::selector::{
    AttributeMatch, AttributeSelector, Combinator, ComplexSelector, CompoundSelector, PseudoClass,
    SelectorList, SelectorStep, TypeSelector,
};
use crate::domain::specificity::Specificity;

/// A selector step and the node it is to be tested against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Position {
    step_index: usize,
    candidate: SnapshotId,
}

impl Position {
    const fn new(step_index: usize, candidate: SnapshotId) -> Self {
        Self {
            step_index,
            candidate,
        }
    }
}

/// The element children of the parent last walked, so that a run of `+` / `~`
/// candidates under one parent lists them once.
#[derive(Debug, Default)]
struct SiblingCache {
    parent: Option<SnapshotId>,
    elements: Vec<SnapshotId>,
}

impl SiblingCache {
    /// The element sibling immediately before `node`. Ids are pre-order, so the
    /// list is sorted and `node` is found by binary search.
    fn before(&mut self, node: NodeRef<'_>, snapshot: &DomSnapshot) -> Option<SnapshotId> {
        self.load(node, snapshot);
        let position = self.elements.binary_search(&node.id()).ok()?;
        self.elements.get(position.checked_sub(1)?).copied()
    }

    fn load(&mut self, node: NodeRef<'_>, snapshot: &DomSnapshot) {
        if self.parent == node.parent() {
            return;
        }
        self.parent = node.parent();
        self.elements = element_siblings(node, snapshot);
    }
}

/// The leftward walk's state: where it may resume after a failure.
///
/// Each restart point is the last candidate tried for a `~` or a descendant
/// combinator. A method answering `None` means no candidate is left anywhere,
/// so the selector does not match.
struct Walk<'snapshot> {
    snapshot: &'snapshot DomSnapshot,
    sibling_restart: Option<Position>,
    ancestor_restart: Option<Position>,
    siblings: SiblingCache,
}

impl<'snapshot> Walk<'snapshot> {
    fn new(snapshot: &'snapshot DomSnapshot) -> Self {
        Self {
            snapshot,
            sibling_restart: None,
            ancestor_restart: None,
            siblings: SiblingCache::default(),
        }
    }

    /// The first candidate for `step_index`, the step to the right of which
    /// matched `right` and is joined to it by `combinator`.
    fn step_left(
        &mut self,
        step_index: usize,
        combinator: Combinator,
        right: SnapshotId,
    ) -> Option<Position> {
        let from = Position::new(step_index, right);
        match combinator {
            Combinator::Descendant => self.enter_ancestors(from),
            Combinator::Child => self.enter_parent(from),
            Combinator::NextSibling => self.earlier_sibling(from).or_else(|| self.next_ancestor()),
            Combinator::SubsequentSibling => self.next_sibling(from),
        }
    }

    /// The candidate to try after one failed its compound.
    fn retry(&mut self) -> Option<Position> {
        match self.sibling_restart.take() {
            Some(tried) => self.next_sibling(tried),
            None => self.next_ancestor(),
        }
    }

    /// A `~` choice further right cannot help once a `>` has to hold: every
    /// sibling shares the parent.
    fn enter_parent(&mut self, from: Position) -> Option<Position> {
        self.sibling_restart = None;
        self.parent_of(from)
    }

    fn enter_ancestors(&mut self, from: Position) -> Option<Position> {
        self.ancestor_restart = Some(from);
        self.next_ancestor()
    }

    /// Moves the latest descendant choice one ancestor up, abandoning every
    /// choice made to its left.
    fn next_ancestor(&mut self) -> Option<Position> {
        self.sibling_restart = None;
        let tried = self.ancestor_restart?;
        self.ancestor_restart = self.parent_of(tried);
        self.ancestor_restart
    }

    /// Moves a `~` choice one sibling back; out of siblings, only a higher
    /// ancestor can still help.
    fn next_sibling(&mut self, tried: Position) -> Option<Position> {
        self.sibling_restart = self.earlier_sibling(tried);
        self.sibling_restart.or_else(|| self.next_ancestor())
    }

    fn parent_of(&self, from: Position) -> Option<Position> {
        let parent = self.snapshot.node(from.candidate)?.parent()?;
        Some(Position::new(from.step_index, parent))
    }

    fn earlier_sibling(&mut self, from: Position) -> Option<Position> {
        let node = self.snapshot.node(from.candidate)?;
        let sibling = self.siblings.before(node, self.snapshot)?;
        Some(Position::new(from.step_index, sibling))
    }
}

/// Whether `selector` selects `node`.
///
/// `node` travels by value: [`NodeRef`] is `Copy` and two words wide, so a
/// reference would only add an indirection (`trivially_copy_pass_by_ref`).
#[must_use]
pub fn matches(selector: &ComplexSelector, node: NodeRef<'_>, snapshot: &DomSnapshot) -> bool {
    walk(selector, node, snapshot, |_| {})
}

/// [`matches`], reporting every position it tests to `observe` — the seam the
/// at-most-once test reads.
fn walk(
    selector: &ComplexSelector,
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
    mut observe: impl FnMut(Position),
) -> bool {
    let Some(subject) = selector.subject_index() else {
        return false;
    };
    let mut walk = Walk::new(snapshot);
    let mut next = Some(Position::new(subject, node.id()));
    while let Some(position) = next {
        observe(position);
        if !position_holds(selector, position, snapshot) {
            next = walk.retry();
            continue;
        }
        let Some(previous) = position.step_index.checked_sub(1) else {
            return true;
        };
        let combinator = combinator_of(selector, position.step_index);
        next = walk.step_left(previous, combinator, position.candidate);
    }
    false
}

/// Whether the compound of `position`'s step holds for its node. Foreign ids
/// hold nothing.
fn position_holds(selector: &ComplexSelector, position: Position, snapshot: &DomSnapshot) -> bool {
    let Some(step) = selector.step(position.step_index) else {
        return false;
    };
    snapshot
        .node(position.candidate)
        .is_some_and(|node| compound_matches(step.compound(), node, snapshot))
}

/// The combinator binding step `step_index` to the one before it.
fn combinator_of(selector: &ComplexSelector, step_index: usize) -> Combinator {
    selector
        .step(step_index)
        .map(SelectorStep::combinator)
        .unwrap_or_default()
}

/// The strongest specificity among the selectors of `list` that match `node`, or
/// `None` when none of them does — the cascade's per-rule weight
/// (CSS Selectors L4 §17).
#[must_use]
pub fn strongest_match(
    list: &SelectorList,
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
) -> Option<Specificity> {
    list.iter()
        .filter(|selector| matches(selector, node, snapshot))
        .map(ComplexSelector::specificity)
        .max()
}

// ---- compound matching --------------------------------------------------

/// Every condition of one compound, against one node. Text and comment nodes
/// never match: a selector selects elements.
fn compound_matches(
    compound: &CompoundSelector,
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
) -> bool {
    if node.kind() != SnapshotNodeKind::Element {
        return false;
    }
    type_matches(compound.type_selector(), node)
        && classes_match(compound.classes(), node)
        && ids_match(compound.ids(), node)
        && attributes_match(compound.attributes(), node)
        && pseudo_classes_match(compound.pseudo_classes(), node, snapshot)
}

fn type_matches(selector: &TypeSelector, node: NodeRef<'_>) -> bool {
    match selector {
        TypeSelector::Universal => true,
        TypeSelector::Named(name) => node.tag().is_some_and(|tag| tag.as_str() == name.as_str()),
    }
}

fn classes_match(classes: &IdentifierList, node: NodeRef<'_>) -> bool {
    let list = node
        .attribute(html::AttributeName::class().as_str())
        .unwrap_or_default();
    classes
        .iter()
        .all(|name| class_list_contains(list, name.as_str()))
}

/// The `class` attribute is a set of whitespace-separated names, so `.wide`
/// matches `class="tall wide"` but not `class="widescreen"`.
fn class_list_contains(list: &str, name: &str) -> bool {
    list.split_whitespace().any(|entry| entry == name)
}

fn ids_match(ids: &IdentifierList, node: NodeRef<'_>) -> bool {
    let actual = node.attribute(html::AttributeName::id().as_str());
    ids.iter().all(|name| actual == Some(name.as_str()))
}

fn attributes_match(selectors: &AttributeSelectors, node: NodeRef<'_>) -> bool {
    selectors
        .iter()
        .all(|selector| attribute_matches(selector, node))
}

fn attribute_matches(selector: &AttributeSelector, node: NodeRef<'_>) -> bool {
    let Some(value) = node.attribute(selector.name().as_str()) else {
        return false;
    };
    match selector.match_kind() {
        AttributeMatch::Exists => true,
        AttributeMatch::Exact(expected) => value == expected,
    }
}

fn pseudo_classes_match(
    classes: &PseudoClasses,
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
) -> bool {
    classes
        .iter()
        .all(|pseudo_class| pseudo_class_matches(pseudo_class, node, snapshot))
}

fn pseudo_class_matches(
    pseudo_class: PseudoClass,
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
) -> bool {
    match pseudo_class {
        PseudoClass::Hover | PseudoClass::Active | PseudoClass::Focus => false,
        PseudoClass::FirstChild => element_index_one_based(node, snapshot) == Some(1),
        PseudoClass::LastChild => is_last_element_child(node, snapshot),
        PseudoClass::Root => node.is_root_element(),
        PseudoClass::NthChild(formula) => nth_child_matches(formula, node, snapshot),
    }
}

fn nth_child_matches(
    formula: crate::domain::selector::NthFormula,
    node: NodeRef<'_>,
    snapshot: &DomSnapshot,
) -> bool {
    element_index_one_based(node, snapshot).is_some_and(|index| formula.matches(index))
}

fn is_last_element_child(node: NodeRef<'_>, snapshot: &DomSnapshot) -> bool {
    let siblings = element_siblings(node, snapshot);
    siblings.last() == Some(&node.id())
}

/// `node`'s 1-based position among its **element** siblings — what
/// `:nth-child()` counts (CSS Selectors L4 §6.6.3 counts element children, and
/// text and comment nodes are not children for its purpose).
fn element_index_one_based(node: NodeRef<'_>, snapshot: &DomSnapshot) -> Option<u32> {
    let siblings = element_siblings(node, snapshot);
    let position = position_among(&siblings, node)?;
    u32::try_from(position.saturating_add(1)).ok()
}

fn position_among(siblings: &[SnapshotId], node: NodeRef<'_>) -> Option<usize> {
    siblings.iter().position(|id| *id == node.id())
}

/// Every element child of `node`'s parent, in document order. Empty when `node`
/// is the projected root, which has no parent to be a child of.
fn element_siblings(node: NodeRef<'_>, snapshot: &DomSnapshot) -> Vec<SnapshotId> {
    let Some(parent) = node.parent().and_then(|id| snapshot.node(id)) else {
        return Vec::new();
    };
    parent
        .children()
        .filter(|id| is_element(*id, snapshot))
        .collect()
}

fn is_element(id: SnapshotId, snapshot: &DomSnapshot) -> bool {
    snapshot
        .node(id)
        .is_some_and(|node| node.kind() == SnapshotNodeKind::Element)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::HashSet;

    use super::*;
    use crate::application::snapshot::snapshot;
    use crate::domain::identifier::Identifier;

    const CASES: usize = 4000;
    const MAXIMUM_ELEMENTS: usize = 14;
    const MAXIMUM_STEPS: usize = 6;

    /// A seeded xorshift, so every run draws the same trees and selectors.
    struct Random(u64);

    impl Random {
        fn below(&mut self, bound: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            let drawn = self.0.checked_rem(u64::try_from(bound).unwrap()).unwrap();
            usize::try_from(drawn).unwrap()
        }

        fn tag(&mut self) -> &'static str {
            ["a", "b"][self.below(2)]
        }
    }

    /// A random tree. Parents are drawn from the latest elements, which gives
    /// both long ancestor chains and long sibling runs.
    fn random_tree(random: &mut Random) -> DomSnapshot {
        let mut tree = dom::DomTree::new();
        let mut elements = vec![tree.document()];
        for _ in 0..=random.below(MAXIMUM_ELEMENTS) {
            let recent = random.below(elements.len().min(4));
            let parent = elements[elements.len().saturating_sub(recent.saturating_add(1))];
            let element = tree
                .create_element(html::TagName::new(random.tag()).unwrap())
                .unwrap();
            tree.append_child(parent, element).unwrap();
            elements.push(element);
        }
        let root = tree.document();
        snapshot(&tree, root)
    }

    fn random_step(random: &mut Random) -> SelectorStep {
        let combinator = [
            Combinator::Descendant,
            Combinator::Child,
            Combinator::NextSibling,
            Combinator::SubsequentSibling,
        ][random.below(4)];
        let mut compound = CompoundSelector::universal();
        if random.below(4) > 0 {
            let name = Identifier::new(random.tag()).unwrap();
            compound.set_type_selector(TypeSelector::Named(name));
        }
        SelectorStep::new(combinator, compound)
    }

    fn random_selector(random: &mut Random) -> ComplexSelector {
        let length = random.below(MAXIMUM_STEPS).saturating_add(1);
        ComplexSelector::new((0..length).map(|_| random_step(random)))
    }

    /// The definition of a match, tried along every path: exponential, obviously
    /// right, and the oracle the greedy walk is held to.
    fn matches_every_path(
        selector: &ComplexSelector,
        position: Position,
        dom: &DomSnapshot,
    ) -> bool {
        if !position_holds(selector, position, dom) {
            return false;
        }
        let Some(previous) = position.step_index.checked_sub(1) else {
            return true;
        };
        let node = dom.node(position.candidate).unwrap();
        every_candidate(combinator_of(selector, position.step_index), node, dom)
            .into_iter()
            .any(|id| matches_every_path(selector, Position::new(previous, id), dom))
    }

    fn every_candidate(
        combinator: Combinator,
        node: NodeRef<'_>,
        dom: &DomSnapshot,
    ) -> Vec<SnapshotId> {
        match combinator {
            Combinator::Descendant => {
                core::iter::successors(node.parent(), |id| dom.node(*id)?.parent()).collect()
            }
            Combinator::Child => node.parent().into_iter().collect(),
            Combinator::NextSibling => earlier_elements(node, dom)
                .last()
                .copied()
                .into_iter()
                .collect(),
            Combinator::SubsequentSibling => earlier_elements(node, dom),
        }
    }

    fn earlier_elements(node: NodeRef<'_>, dom: &DomSnapshot) -> Vec<SnapshotId> {
        element_siblings(node, dom)
            .into_iter()
            .filter(|id| *id < node.id())
            .collect()
    }

    /// Runs one walk, asserting that no (step, node) pair is tested twice.
    fn walk_once_per_pair(
        selector: &ComplexSelector,
        node: NodeRef<'_>,
        dom: &DomSnapshot,
    ) -> bool {
        let mut tested = HashSet::new();
        walk(selector, node, dom, |position| {
            assert!(
                tested.insert((position.step_index, position.candidate)),
                "`{selector}` tested {position:?} twice from {} in {dom:?}",
                node.id()
            );
        })
    }

    #[test]
    fn the_greedy_walk_agrees_with_every_path_and_never_repeats_a_test() {
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        let mut outcomes = [0_usize; 2];
        for _ in 0..CASES {
            let dom = random_tree(&mut random);
            let selector = random_selector(&mut random);
            let subject = selector.subject_index().unwrap();
            for id in dom.nodes_in_document_order() {
                let expected = matches_every_path(&selector, Position::new(subject, id), &dom);
                let actual = walk_once_per_pair(&selector, dom.node(id).unwrap(), &dom);
                assert_eq!(actual, expected, "`{selector}` on {id} in {dom:?}");
                outcomes[usize::from(actual)] = outcomes[usize::from(actual)].saturating_add(1);
            }
        }
        assert!(
            outcomes.iter().all(|count| *count > 1000),
            "both outcomes must be exercised: {outcomes:?}"
        );
    }
}
