//! `rem` resolves against the root element's `font-size` (CSS Values L4
//! §6.1.1, issue #221) — through the cascade, every layout path that reads a
//! length, and trees styled without the cascade.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use css::{
    BlockLayout, CascadeResolver, ComputedStyle, DomSnapshot, LayoutBox, LayoutBoxTree,
    LayoutEngine, Length, NodeRef, Origin, RootFontSize, Sizing, SnapshotId, StyledTree, UaCascade,
    ViewportConstraints, parse_stylesheet, snapshot,
};
use graphics::Au;

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

/// `<html><div id="a"><div id="b">x</div></div></html>`.
fn page() -> DomSnapshot {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    let html = element(&mut tree, document, "html", "html");
    let outer = element(&mut tree, html, "div", "a");
    let inner = element(&mut tree, outer, "div", "b");
    let text = tree.create_text(dom::TextContent::new("x"));
    tree.append_child(inner, text).unwrap();
    snapshot(&tree, document)
}

fn element(tree: &mut dom::DomTree, parent: dom::NodeId, tag: &str, id: &str) -> dom::NodeId {
    let node = tree.create_element(html::TagName::new(tag).unwrap());
    tree.append_child(parent, node).unwrap();
    tree.set_attribute(
        node,
        html::AttributeName::new("id").unwrap(),
        html::AttributeValue::new(id),
    )
    .unwrap();
    node
}

const fn viewport() -> ViewportConstraints {
    ViewportConstraints::new(au(800), au(600))
}

struct Page {
    dom: DomSnapshot,
    styled: StyledTree,
    boxes: LayoutBoxTree,
}

impl Page {
    /// [`page`] cascaded with `source` and laid out 800px wide.
    fn new(source: &str) -> Self {
        let dom = page();
        let sheet = parse_stylesheet(source, Origin::Author)
            .expect("author CSS parses")
            .matching_viewport(&viewport());
        let styled = UaCascade::new()
            .resolve(&dom, &sheet)
            .expect("cascade resolves");
        Self::laid_out(dom, styled)
    }

    fn laid_out(dom: DomSnapshot, styled: StyledTree) -> Self {
        let boxes = BlockLayout::monospace()
            .layout(&styled, &viewport())
            .expect("layout succeeds");
        Self { dom, styled, boxes }
    }

    fn find(&self, id: &str) -> SnapshotId {
        self.dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
            .unwrap_or_else(|| panic!("no element with id=\"{id}\""))
    }

    fn font_size(&self, id: &str) -> Length {
        let node = self.styled.node(self.find(id)).expect("styled");
        node.style().font_size()
    }

    fn boxed(&self, id: &str) -> &LayoutBox {
        self.boxes.box_of(self.find(id)).expect("a box")
    }

    fn width_of(&self, id: &str) -> Au {
        self.boxed(id).content().size().width()
    }

    fn left_of(&self, id: &str) -> Au {
        self.boxed(id).border_box().min_x()
    }
}

#[test]
fn a_rem_margin_reads_the_root_size_not_the_elements_own() {
    let page = Page::new("html { font-size: 20px } #a { font-size: 2em; margin-top: 1rem }");

    assert_eq!(page.font_size("a"), Length::Pixels(40.0));
    assert_eq!(page.boxed("a").margin().top(), au(20));
}

#[test]
fn a_nested_rem_font_size_does_not_compound() {
    let page = Page::new("#a, #b { font-size: 1.5rem }");

    assert_eq!(page.font_size("a"), Length::Pixels(24.0));
    assert_eq!(page.font_size("b"), Length::Pixels(24.0));
}

#[test]
fn rem_in_the_roots_own_font_size_reads_the_initial_size() {
    let page = Page::new("html { font-size: 1.25rem; padding-left: 1rem } #a { width: 2rem }");

    assert_eq!(page.font_size("html"), Length::Pixels(20.0));
    assert_eq!(page.styled.root_font_size(), RootFontSize::new(au(20)));
    assert_eq!(page.left_of("a"), au(20), "the root's own padding");
    assert_eq!(page.width_of("a"), au(40));
}

#[test]
fn a_media_query_reads_the_initial_size_whatever_the_root_declares() {
    // 50rem is 800px at the initial 16px, the viewport's width.
    let page = Page::new(
        "html { font-size: 20px } \
         @media (min-width: 50rem) { #a { width: 1rem } } \
         @media (max-width: 49rem) { #b { width: 3px } }",
    );

    assert_eq!(page.width_of("a"), au(20));
    assert_eq!(page.width_of("b"), au(20), "the narrow rule does not apply");
}

#[test]
fn rem_reaches_flex_items_relative_insets_and_shrink_to_fit() {
    let flex = Page::new(
        "html { font-size: 20px } #a { display: flex } \
         #b { font-size: 10px; flex-basis: 5rem; flex-shrink: 0; position: relative; left: 1rem }",
    );
    assert_eq!(flex.width_of("b"), au(100));
    assert_eq!(flex.left_of("b"), au(20));

    let column = Page::new(
        "html { font-size: 20px } #a { display: flex; flex-direction: column } \
         #b { font-size: 10px; height: 5rem }",
    );
    assert_eq!(column.boxed("b").content().size().height(), au(100));

    let fitted = Page::new(
        "html { font-size: 20px } #a { display: inline-block } \
         #b { font-size: 10px; width: 5rem; margin-left: 1rem }",
    );
    assert_eq!(
        fitted.width_of("a"),
        au(120),
        "intrinsic widths read the root"
    );

    let row = Page::new(
        "html { font-size: 20px } #a { display: flex } \
         #b { font-size: 10px; min-width: 5rem }",
    );
    assert_eq!(row.width_of("b"), au(100));
}

#[test]
fn a_tree_styled_without_the_cascade_resolves_rem_too() {
    let dom = page();
    let styled = StyledTree::recompute_in_document_order(&dom, |node: NodeRef<'_>, parent| {
        let base = parent.map_or_else(ComputedStyle::initial, ComputedStyle::inheriting_from);
        let base = base.with_display(css::Display::Block);
        match node.attribute("id") {
            Some("html") => base.with_font_size(Length::Rem(1.25)),
            Some("a") => base.with_width(Sizing::Fixed(Length::Rem(2.0))),
            _ => base,
        }
    });
    let page = Page::laid_out(dom, styled);

    assert_eq!(page.font_size("html"), Length::Pixels(20.0));
    assert_eq!(page.width_of("a"), au(40));
}

#[test]
fn a_tree_without_a_root_element_reads_the_initial_size() {
    let tree = dom::DomTree::new();
    let document = tree.document();
    let empty = snapshot(&tree, document);
    let styled = StyledTree::recompute_in_document_order(&empty, |_, _| ComputedStyle::initial());

    assert_eq!(styled.root_font_size(), RootFontSize::INITIAL);
}

#[test]
fn a_descendants_rem_font_size_reads_the_declared_root_size() {
    let page =
        Page::new("html { font-size: 20px } #a { font-size: 0.5rem } #b { font-size: 2rem }");

    assert_eq!(page.font_size("a"), Length::Pixels(10.0));
    assert_eq!(page.font_size("b"), Length::Pixels(40.0));
}

#[test]
fn a_content_sized_row_reads_its_items_rem_sizes_from_the_root() {
    for held in ["flex-basis: 5rem; flex-shrink: 0", "min-width: 5rem"] {
        // `#a` is an item of the root's row, so it is as wide as `#b` asks.
        let page = Page::new(&format!(
            "html {{ font-size: 20px; display: flex }} #a {{ display: flex }} \
             #b {{ font-size: 10px; {held} }}"
        ));

        assert_eq!(page.width_of("a"), au(100), "{held}");
    }
}

#[test]
fn the_first_top_level_element_sets_the_root_size() {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    element(&mut tree, document, "div", "first");
    element(&mut tree, document, "span", "second");
    let dom = snapshot(&tree, document);

    let styled = StyledTree::recompute_in_document_order(&dom, |node: NodeRef<'_>, _| {
        let size = match node.attribute("id") {
            Some("first") => 20.0,
            _ => 10.0,
        };
        ComputedStyle::initial().with_font_size(Length::Pixels(size))
    });

    assert_eq!(styled.root_font_size(), RootFontSize::new(au(20)));
}
