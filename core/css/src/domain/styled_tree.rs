//! [`StyledTree`] — the computed value of every node after the cascade
//! (`PRD-007:39`).
//!
//! It mirrors the DOM shape (`parent` + `children` per node) because
//! [`crate::LayoutEngine::layout`] is handed **only** a `&StyledTree`
//! (`PRD-007:56-60`) — the structure has to travel inside the aggregate.
//! Building one goes through [`StyledTree::recompute_in_document_order`], a
//! single parent-before-child pass so an inheriting resolver always sees its
//! parent's finished style. The one node with no DOM counterpart, the built-in
//! summary of a `<details>` that has none (issue #92), is appended after them.

use html::TagName;

use std::iter::once;

use crate::domain::computed::display::Display;
use crate::domain::computed::inline_style::WhiteSpace;
use crate::domain::computed::list_style::{ListStyle, ListStylePosition, ListStyleType};
use crate::domain::computed::style::ComputedStyle;
use crate::domain::disclosure::{DEFAULT_SUMMARY_LABEL, Disclosures};
use crate::domain::dom_snapshot::{ChildIds, DomSnapshot, NodeRef, SnapshotId, SnapshotNodeKind};
use crate::domain::font_context::{FontContext, RootFontSize};
use crate::domain::input_type::InputType;
use crate::domain::language::Language;
use crate::domain::length::Length;
use crate::domain::list_marker::{ItemFacts, MarkerKind, counter_text, number_items};
use crate::domain::node_role::NodeRole;
use crate::domain::replaced::ReplacedElement;
use crate::domain::text::TextRun;

/// One node's computed style, plus its place in the tree, the character data it
/// carries, and whether it is a replaced element whose size comes from a
/// resource.
///
/// [`crate::LayoutEngine::layout`] is handed **only** a `&StyledTree`
/// (`PRD-007:56-60`), so an inline formatting context can reach the text only if
/// the text travels inside the aggregate, and layout asks [`crate::NaturalSizes`]
/// for any node carrying [`ReplacedElement`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StyledNode {
    node: SnapshotId,
    parent: Option<SnapshotId>,
    children: ChildIds,
    style: ComputedStyle,
    text: Option<TextRun>,
    replaced: Option<ReplacedElement>,
    is_foreign_descendant: bool,
    is_body_of_root: bool,
    role: NodeRole,
    marker: Option<MarkerKind>,
    is_generated: bool,
    language: Option<Language>,
}

impl StyledNode {
    /// The summary a `<details>` without one shows: a list item holding its own
    /// text, styled by inheritance alone, out of reach of `summary` rules.
    fn default_summary(
        id: SnapshotId,
        details: SnapshotId,
        style: &ComputedStyle,
        is_open: bool,
        language: Option<Language>,
    ) -> Self {
        let triangle = if is_open {
            ListStyleType::DisclosureOpen
        } else {
            ListStyleType::DisclosureClosed
        };
        let list_style = ListStyle::new(triangle, ListStylePosition::Inside);
        Self {
            node: id,
            parent: Some(details),
            children: ChildIds::from_ids(once(label_of(id))),
            style: ComputedStyle::inheriting_from(style)
                .with_display(Display::ListItem)
                .with_list_style(list_style),
            text: None,
            replaced: None,
            is_foreign_descendant: false,
            is_body_of_root: false,
            role: NodeRole::Ordinary,
            marker: None,
            is_generated: true,
            language,
        }
    }

    /// The text of the built-in summary `summary`, a node of its own so that
    /// a marker can sit beside it (issue #71).
    fn summary_label(summary: &Self) -> Self {
        Self {
            node: label_of(summary.node),
            parent: Some(summary.node),
            children: ChildIds::new(),
            style: ComputedStyle::inheriting_from(&summary.style).with_display(Display::Inline),
            text: Some(TextRun::new(DEFAULT_SUMMARY_LABEL)),
            replaced: None,
            is_foreign_descendant: false,
            is_body_of_root: false,
            role: NodeRole::Text,
            marker: None,
            is_generated: true,
            language: summary.language,
        }
    }

    /// The marker of the list item `item`, numbered `number`, or `None` when
    /// its `list-style-type` shows none (issue #71). Its text keeps the space
    /// that sets it apart from the content.
    fn marker_of(id: SnapshotId, item: &Self, number: i32) -> Option<Self> {
        let list_style = item.style.list_style().kind();
        let marker = MarkerKind::of(list_style)?;
        let style = ComputedStyle::inheriting_from(&item.style)
            .with_display(Display::Inline)
            .with_white_space(WhiteSpace::Pre);
        Some(Self {
            node: id,
            parent: Some(item.node),
            children: ChildIds::new(),
            style,
            text: counter_text(list_style, number).map(TextRun::new),
            replaced: None,
            is_foreign_descendant: false,
            is_body_of_root: false,
            role: NodeRole::Ordinary,
            marker: Some(marker),
            is_generated: true,
            language: item.language,
        })
    }

    /// Whether this list item may have a marker: what draws its content from
    /// a resource or an attribute has no room for one.
    const fn takes_a_marker(&self) -> bool {
        self.replaced.is_none() && self.text.is_none() && !self.is_foreign_descendant
    }

    /// Whether this is a marker beside its item rather than on its first line.
    #[must_use]
    pub fn is_outside_marker(&self) -> bool {
        self.marker.is_some() && self.style.list_style().position() == ListStylePosition::Outside
    }

    /// The marker this node is, or `None` for anything but a list item's
    /// marker (issue #71).
    #[must_use]
    pub const fn marker(&self) -> Option<MarkerKind> {
        self.marker
    }

    #[must_use]
    pub const fn node(&self) -> SnapshotId {
        self.node
    }

    /// The character data of a text node, or `None` for anything else.
    #[must_use]
    pub const fn text(&self) -> Option<&TextRun> {
        self.text.as_ref()
    }

    /// Whether this node is a replaced element (`<img>`, `<video>`, …), whose
    /// size comes from a resource only layout asks about (through
    /// [`crate::NaturalSizes`], issue #83).
    #[must_use]
    pub const fn is_replaced(&self) -> bool {
        self.replaced.is_some()
    }

    /// The replaced element this node is, or `None`.
    pub(crate) const fn replaced(&self) -> Option<ReplacedElement> {
        self.replaced
    }

    /// Whether this node sits on a line as one unbreakable box: an
    /// `inline-block`, a marker drawn as a shape, or a replaced element with `display: inline` (CSS 2.1
    /// §9.2.2 — its content is the resource, never line boxes; issue #83).
    #[must_use]
    pub const fn is_atomic_inline(&self) -> bool {
        let display = self.style.display();
        display.is_inline_block()
            || matches!(self.marker, Some(MarkerKind::Shape(_)))
            || (self.replaced.is_some() && matches!(display, Display::Inline))
    }

    /// Whether this node sits inside foreign content (<svg>, <math>).
    #[must_use]
    pub const fn is_foreign_descendant(&self) -> bool {
        self.is_foreign_descendant
    }

    /// Whether this is the root element's first `<body>`, whose `overflow`
    /// goes to the viewport while the root's is `visible` (CSS Overflow L3
    /// §3.3) — a structural fact layout needs, since it never sees tags.
    #[must_use]
    pub const fn is_body_of_root(&self) -> bool {
        self.is_body_of_root
    }

    /// What this node is to layout beyond its style — a `<br>` is a forced
    /// line break (issue #82), a structural fact layout needs since it never
    /// sees tags.
    #[must_use]
    pub const fn role(&self) -> NodeRole {
        self.role
    }

    /// Whether the styled tree made this node up, so that no [`DomSnapshot`]
    /// node answers to its id: the built-in summary of a `<details>` (issue
    /// #92). A consumer mapping it back to the document goes to its
    /// [`parent`](Self::parent).
    #[must_use]
    pub const fn is_generated(&self) -> bool {
        self.is_generated
    }

    /// The language of its content: the nearest `lang` attribute on the node
    /// or above it, or `None` when that says nothing.
    #[must_use]
    pub const fn language(&self) -> Option<Language> {
        self.language
    }

    #[must_use]
    pub const fn parent(&self) -> Option<SnapshotId> {
        self.parent
    }

    #[must_use]
    pub const fn children(&self) -> &ChildIds {
        &self.children
    }

    #[must_use]
    pub const fn style(&self) -> &ComputedStyle {
        &self.style
    }
}

/// The whole tree of computed styles.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StyledTree {
    nodes: Vec<StyledNode>,
    root: SnapshotId,
    root_font_size: RootFontSize,
}

impl StyledTree {
    /// The id of the root node.
    #[must_use]
    pub const fn root(&self) -> SnapshotId {
        self.root
    }

    /// The root element's computed `font-size`, what `rem` resolves against;
    /// the initial `16px` for a tree with no root element.
    #[must_use]
    pub const fn root_font_size(&self) -> RootFontSize {
        self.root_font_size
    }

    /// The styled node for `id`, or `None`.
    #[must_use]
    pub fn node(&self, id: SnapshotId) -> Option<&StyledNode> {
        self.nodes.get(id.index())
    }

    /// Every styled node in document order, then each built-in summary (issue
    /// #92), whose `id` no [`DomSnapshot`] node answers to.
    pub fn nodes_in_document_order(&self) -> impl Iterator<Item = &StyledNode> + '_ {
        self.nodes.iter()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Builds a styled tree by calling `compute` once per node, in document
    /// order, passing the parent's already-computed style (or `None` at the
    /// root). Pre-order construction of the snapshot guarantees the parent is
    /// finished before the child is visited. A `<br>`'s `display` is then made
    /// `inline` unless it is `none` (issue #82), and the root element's is
    /// blockified last (CSS Display L3 §2.7), whatever `compute` returned — so
    /// even a `<br>` root is never inline-level. The root element's
    /// `font-size` is made absolute against the initial `16px` too, so its own
    /// `rem` is never resolved against itself (CSS Values L4 §6.1.1).
    ///
    /// Every child of a closed `<details>` but its first `<summary>` is then
    /// `display: none`. That `<summary>` is the first child of its `<details>`
    /// wherever the document has it, and a `<details>` without one gets a first
    /// child of its own reading "Details" (WHATWG HTML §15.5.5, issue #92).
    #[must_use]
    pub fn recompute_in_document_order(
        snapshot: &DomSnapshot,
        mut compute: impl FnMut(NodeRef<'_>, Option<&ComputedStyle>) -> ComputedStyle,
    ) -> Self {
        let mut nodes: Vec<StyledNode> = Vec::with_capacity(snapshot.len());
        // The first element under the document: a later sibling, which only a
        // tree built outside the parser holds, never resizes the page.
        let mut first_root = None;
        let mut disclosures = Disclosures::default();
        let mut default_summaries: Vec<StyledNode> = Vec::new();
        for id in snapshot.nodes_in_document_order() {
            let Some(node_ref) = snapshot.node(id) else {
                continue;
            };
            let computed = compute(node_ref, parent_style_of(&nodes, node_ref));
            let role = NodeRole::for_node(node_ref.kind(), node_ref.tag());
            let is_foreign_descendant = inside_foreign_content(snapshot, &nodes, node_ref);
            let mut style = blockified_at_root(inline_when_line_break(computed, role), node_ref);
            if node_ref.is_root_element() {
                let size = style.computed_font_size(FontContext::INITIAL);
                first_root.get_or_insert_with(|| RootFontSize::new(size));
                style = style.with_font_size(Length::Pixels(size.to_px().get()));
            }
            let style = disclosures.apply(style, node_ref.parent(), id);
            let language = language_of(&nodes, node_ref);
            disclosures.record(node_ref, id);
            let needs_summary = disclosures.needs_default_summary(id) && !is_foreign_descendant;
            let default_summary = needs_summary.then(|| {
                let summary_id =
                    SnapshotId::from_index(snapshot.len().saturating_add(default_summaries.len()));
                let is_open = disclosures.is_open(id);
                let summary =
                    StyledNode::default_summary(summary_id, id, &style, is_open, language);
                let label = StyledNode::summary_label(&summary);
                default_summaries.extend([summary, label]);
                summary_id
            });
            nodes.push(StyledNode {
                node: id,
                parent: node_ref.parent(),
                children: summary_first(node_ref, disclosures.summary_of(id), default_summary),
                style,
                text: character_data_of(node_ref, is_foreign_descendant),
                replaced: ReplacedElement::for_node(node_ref),
                is_foreign_descendant,
                is_body_of_root: node_ref.is_body_of_root(),
                role,
                marker: None,
                is_generated: false,
                language,
            });
        }
        nodes.append(&mut default_summaries);
        append_markers(snapshot, &mut nodes);
        Self {
            nodes,
            root: snapshot.root(),
            root_font_size: first_root.unwrap_or(RootFontSize::INITIAL),
        }
    }
}

/// Gives every list item that shows a marker one, as its first child (CSS
/// Lists L3 §3.1, issue #71). A second pass: a `reversed` list numbers its
/// first item from how many it has.
fn append_markers(snapshot: &DomSnapshot, nodes: &mut Vec<StyledNode>) {
    let facts: Vec<ItemFacts<'_>> = nodes
        .iter()
        .map(|styled| ItemFacts {
            parent: styled.parent.map(SnapshotId::index),
            node: snapshot.node(styled.node),
            is_list_item: styled.style.display() == Display::ListItem,
            is_hidden: styled.style.display().is_none(),
        })
        .collect();
    for (index, number) in number_items(&facts) {
        let id = SnapshotId::from_index(nodes.len());
        let Some(item) = nodes.get_mut(index).filter(|item| item.takes_a_marker()) else {
            continue;
        };
        let Some(marker) = StyledNode::marker_of(id, item, number) else {
            continue;
        };
        item.children = ChildIds::from_ids(once(id).chain(item.children.iter()));
        nodes.push(marker);
    }
}

/// The id of the text of the built-in summary `summary`: the next one.
fn label_of(summary: SnapshotId) -> SnapshotId {
    SnapshotId::from_index(summary.index().saturating_add(1))
}

/// The children of `node_ref`, a `<details>`'s summary (its own or the built-in
/// one) ahead of the rest, as the spec slots it (WHATWG HTML §15.5.5).
fn summary_first(
    node_ref: NodeRef<'_>,
    own: Option<SnapshotId>,
    built_in: Option<SnapshotId>,
) -> ChildIds {
    let rest = node_ref.children().filter(|&child| Some(child) != own);
    ChildIds::from_ids(own.or(built_in).into_iter().chain(rest))
}

/// Whether an ancestor is foreign content, from what the parent already knows:
/// walking the ancestors of every node is quadratic in the depth (issue #167).
fn inside_foreign_content(
    snapshot: &DomSnapshot,
    nodes: &[StyledNode],
    node_ref: NodeRef<'_>,
) -> bool {
    let Some(parent_id) = node_ref.parent() else {
        return false;
    };
    let foreign_parent = snapshot.node(parent_id).is_some_and(NodeRef::is_foreign);
    let foreign_above = nodes
        .get(parent_id.index())
        .is_some_and(StyledNode::is_foreign_descendant);
    foreign_parent || foreign_above
}

/// The root element's `display` is blockified (CSS Display L3 §2.7): with
/// `inline` as the initial value, `html { display: inline }` must not put the
/// whole page into one line run. Applied here, where every
/// [`crate::CascadeResolver`] builds its tree, so no adapter can skip it; it
/// changes the computed value.
fn blockified_at_root(style: ComputedStyle, node_ref: NodeRef<'_>) -> ComputedStyle {
    if !node_ref.is_root_element() {
        return style;
    }
    let display = style.display().blockified();
    style.with_display(display)
}

/// A `<br>` or `<wbr>` is inline-level whatever its author `display`, unless `none`
/// (WHATWG HTML §15.3.4, `br { display-outside: newline }`): coerced here, like
/// the root's blockification, so block, flex and block-in-inline segmentation
/// see an ordinary inline box and no resolver can skip the rule (issue #82).
fn inline_when_line_break(style: ComputedStyle, role: NodeRole) -> ComputedStyle {
    let is_inline_only = role.is_line_break() || role.is_break_opportunity();
    if !is_inline_only || style.display().is_none() {
        return style;
    }
    style.with_display(Display::Inline)
}

/// The text a node contributes to an inline formatting context.
///
/// For ordinary nodes only a `Text` node has any: a comment's character data
/// is markup, never rendered content.
///
/// For `<input>` and `<select>` elements the inline text is synthesized from the
/// element's attributes or selected `<option>` rather than from a child text node —
/// the controls have no direct text children in the page flow, but layout needs
/// a label/value to paint (issue #87). An `<img>` carries its `alt`, which layout
/// shows only when the image is unavailable (WHATWG HTML §15.4.2, issue #83).
fn character_data_of(node_ref: NodeRef<'_>, is_foreign_descendant: bool) -> Option<TextRun> {
    if node_ref.kind() == SnapshotNodeKind::Text {
        if is_foreign_descendant {
            return None;
        }
        return node_ref.text().map(TextRun::new);
    }
    synthesized_text(node_ref)
}

/// Returns a synthetic [`TextRun`] for the elements that display text of their
/// own rather than their children's (`<input>` labels/values, a `<select>`'s
/// selected option, an `<img>`'s `alt`), or `None` for every other element kind.
fn synthesized_text(node_ref: NodeRef<'_>) -> Option<TextRun> {
    match node_ref.tag() {
        Some(TagName::Input) => synthesized_input_text(node_ref),
        Some(TagName::Select) => synthesized_select_text(node_ref),
        Some(TagName::Img) => alternative_text(node_ref),
        _ => None,
    }
}

/// An `<img>`'s non-empty `alt`: `alt=""` says the image is decorative, so it
/// shows nothing at all.
fn alternative_text(node_ref: NodeRef<'_>) -> Option<TextRun> {
    let alt = node_ref.attribute("alt")?;
    if alt.is_empty() {
        return None;
    }
    Some(TextRun::new(alt))
}

/// Returns a synthetic [`TextRun`] for `<input>` elements that have a visible
/// label or value derived from their attributes, or `None` for every other state.
fn synthesized_input_text(node_ref: NodeRef<'_>) -> Option<TextRun> {
    let input_type = InputType::from_attribute(node_ref.attribute("type"));
    let label = input_type.label(node_ref.attribute("value"))?;
    if label.is_empty() {
        return None;
    }
    Some(TextRun::new(label))
}

/// Returns a synthetic [`TextRun`] for a `<select>` element representing the
/// selected (or first) `<option>` child.
fn synthesized_select_text(node_ref: NodeRef<'_>) -> Option<TextRun> {
    let mut first_option_text: Option<String> = None;

    for child_id in node_ref.children() {
        let Some(child_ref) = node_ref.child_node(child_id) else {
            continue;
        };
        if child_ref.tag() != Some(&TagName::Option) {
            continue;
        }
        let text = extract_element_text(child_ref);
        if child_ref.attribute("selected").is_some() {
            return Some(TextRun::new(text));
        }
        if first_option_text.is_none() {
            first_option_text = Some(text);
        }
    }

    first_option_text.map(TextRun::new)
}

/// Concatenates direct text children of `element_ref`.
fn extract_element_text(element_ref: NodeRef<'_>) -> String {
    let mut content = String::new();
    for child_id in element_ref.children() {
        let Some(child_ref) = element_ref.child_node(child_id) else {
            continue;
        };
        if child_ref.kind() != SnapshotNodeKind::Text {
            continue;
        }
        if let Some(text) = child_ref.text() {
            content.push_str(text);
        }
    }
    content
}

/// The language `node_ref`'s own `lang` names, else its parent's: an empty
/// attribute says the language is unknown.
fn language_of(nodes: &[StyledNode], node_ref: NodeRef<'_>) -> Option<Language> {
    if let Some(value) = node_ref.attribute("lang") {
        return Language::from_attribute(value);
    }
    let parent = node_ref.parent()?;
    nodes.get(parent.index()).and_then(StyledNode::language)
}

/// The already-computed style of `node_ref`'s parent, looked up by index — safe
/// because a parent's id is always smaller than its child's.
fn parent_style_of<'nodes>(
    nodes: &'nodes [StyledNode],
    node_ref: NodeRef<'_>,
) -> Option<&'nodes ComputedStyle> {
    node_ref
        .parent()
        .and_then(|parent_id| nodes.get(parent_id.index()))
        .map(StyledNode::style)
}
