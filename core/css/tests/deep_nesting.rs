//! Layout depth costs heap, never stack (issue #167): `display: inline` is the
//! initial value, so a page nests as deeply as its author likes, and a stack
//! overflow aborts the process without a chance to trap it. Each case nests
//! far past what a test thread's stack could recurse through.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use css::domain::computed::flex::{FlexDirection, FlexStyle};
use css::{
    BlockLayout, CascadeResolver, ComputedStyle, Display, LayoutBoxTree, LayoutEngine, NodeRef,
    StyledTree, UaCascade, ViewportConstraints, collect_style_sheets, snapshot,
};
use dom::{DomTree, NodeId, TextContent};
use graphics::Au;
use html::{AttributeName, AttributeValue, TagName};

const DEPTH: usize = 100_000;

/// What one level of a chain computes to.
#[derive(Clone, Copy)]
enum Level {
    Inline,
    Block,
    InlineBlock,
    FlexRow,
    FlexColumn,
}

impl Level {
    const fn tag(self) -> &'static str {
        match self {
            Self::Inline => "span",
            Self::Block => "div",
            Self::InlineBlock => "button",
            Self::FlexRow => "nav",
            Self::FlexColumn => "aside",
        }
    }

    fn style_of(node: NodeRef<'_>, parent: Option<&ComputedStyle>) -> ComputedStyle {
        let style = parent.map_or_else(ComputedStyle::initial, ComputedStyle::inheriting_from);
        match node.tag().map(TagName::as_str) {
            Some("html" | "body" | "div") => style.with_display(Display::Block),
            Some("button") => style.with_display(Display::InlineBlock),
            Some("nav") => style.with_display(Display::Flex),
            Some("aside") => style
                .with_display(Display::Flex)
                .with_flex(FlexStyle::initial().with_direction(FlexDirection::Column)),
            _ => style,
        }
    }
}

/// `depth` elements nested in one another around the text `x`, the element at
/// level `n` being `levels[n % levels.len()]` as `(tag, style)`. Built from the
/// inside out, so that no insertion walks the chain already built.
fn nested(levels: &[(&str, &str)], depth: usize) -> DomTree {
    let mut tree = DomTree::new();
    let mut inner = tree.create_text(TextContent::new("x")).unwrap();
    for level in (0..depth).rev() {
        let (tag, style) = levels
            .get(level.checked_rem(levels.len()).unwrap())
            .copied()
            .unwrap();
        inner = wrap(&mut tree, inner, tag, style);
    }
    let body = wrap(&mut tree, inner, "body", "");
    let html = wrap(&mut tree, body, "html", "");
    let document = tree.document();
    tree.append_child(document, html).unwrap();
    tree
}

fn wrap(tree: &mut DomTree, child: NodeId, tag: &str, style: &str) -> NodeId {
    let element = tree.create_element(TagName::new(tag).unwrap()).unwrap();
    if !style.is_empty() {
        tree.set_attribute(
            element,
            AttributeName::new("style").unwrap(),
            AttributeValue::new(style),
        )
        .unwrap();
    }
    tree.append_child(element, child).unwrap();
    element
}

fn lay_out(styled: &StyledTree) -> LayoutBoxTree {
    let viewport = ViewportConstraints::new(
        Au::from_whole_px(800).unwrap(),
        Au::from_whole_px(600).unwrap(),
    );
    BlockLayout::monospace().layout(styled, &viewport).unwrap()
}

/// Lays out a [`DEPTH`]-like chain cycling through `levels`, styled without a
/// cascade: selector matching walks every ancestor, which is quadratic here
/// and not what is under test.
fn lay_out_chain(levels: &[Level], depth: usize) -> usize {
    let tags: Vec<(&str, &str)> = levels.iter().map(|level| (level.tag(), "")).collect();
    let tree = nested(&tags, depth);
    let dom = snapshot(&tree, tree.document());
    let styled = StyledTree::recompute_in_document_order(&dom, Level::style_of);
    lay_out(&styled).len()
}

/// Every level got a box, the innermost text included.
fn assert_every_level_has_a_box(levels: &[Level]) {
    let boxes = lay_out_chain(levels, DEPTH);
    assert!(boxes > DEPTH, "{boxes} boxes for {DEPTH} levels");
}

#[test]
fn nested_inline_boxes_lay_out_at_any_depth() {
    assert_every_level_has_a_box(&[Level::Inline]);
}

#[test]
fn nested_blocks_lay_out_at_any_depth() {
    assert_every_level_has_a_box(&[Level::Block]);
}

#[test]
fn a_block_under_deep_inline_boxes_splits_every_one_of_them() {
    let mut levels = vec![Level::Inline; 999];
    levels.push(Level::Block);
    // The spans around a block hold no line of their own, so no box: the
    // twenty blocks and the text are what is left.
    assert!(lay_out_chain(&levels, 20_000) > 20);
}

#[test]
fn nested_inline_blocks_lay_out_at_any_depth() {
    assert_every_level_has_a_box(&[Level::InlineBlock]);
}

#[test]
fn inline_blocks_under_inline_boxes_and_blocks_lay_out_at_any_depth() {
    assert_every_level_has_a_box(&[
        Level::Inline,
        Level::InlineBlock,
        Level::Block,
        Level::InlineBlock,
    ]);
}

#[test]
fn nested_flex_containers_lay_out_at_any_depth() {
    assert_every_level_has_a_box(&[Level::FlexRow]);
    assert_every_level_has_a_box(&[Level::FlexColumn]);
    assert_every_level_has_a_box(&[Level::FlexRow, Level::FlexColumn, Level::Inline]);
}

#[test]
fn flex_containers_and_inline_blocks_nested_in_each_other_lay_out_at_any_depth() {
    assert_every_level_has_a_box(&[
        Level::InlineBlock,
        Level::FlexRow,
        Level::InlineBlock,
        Level::FlexColumn,
        Level::Block,
    ]);
}

#[test]
fn offsets_accumulate_once_per_level() {
    let tree = nested(&[("div", "position:relative; left:1px")], 1_000);
    let dom = snapshot(&tree, tree.document());
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new().resolve(&dom, &sheets).unwrap();
    let boxes = lay_out(&styled);
    let innermost = boxes
        .boxes_in_document_order()
        .map(|laid| laid.content().min_x())
        .max();
    // The body's 8px margin, then 1px per level.
    assert_eq!(innermost, Au::from_whole_px(1_008));
}
