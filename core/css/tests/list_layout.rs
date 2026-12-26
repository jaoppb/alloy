//! Where list markers go (CSS Lists L3 §3, issue #71), measured with the
//! monospace measurer.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use css::{
    BlockLayout, CascadeResolver, LayoutBox, LayoutBoxTree, LayoutEngine, StyledNode, StyledTree,
    UaCascade, ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::Au;

struct Page {
    styled: StyledTree,
    boxes: LayoutBoxTree,
}

impl Page {
    fn new(body: &str) -> Self {
        let markup = format!("<!doctype html><html><body>{body}</body></html>");
        let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
        let dom = snapshot(&tree, tree.document());
        let sheets = collect_style_sheets(&dom);
        let styled = UaCascade::new()
            .resolve(&dom, &sheets)
            .expect("the cascade resolves");
        let viewport = ViewportConstraints::new(
            Au::from_whole_px(800).unwrap(),
            Au::from_whole_px(600).unwrap(),
        );
        let boxes = BlockLayout::monospace()
            .layout(&styled, &viewport)
            .expect("layout succeeds");
        Self { styled, boxes }
    }

    /// The first line fragment reading `text`.
    fn line(&self, text: &str) -> &LayoutBox {
        self.boxes
            .boxes_in_document_order()
            .find(|laid| laid.text().is_some_and(|line| line.as_str() == text))
            .unwrap_or_else(|| panic!("no line reads {text:?}"))
    }

    fn markers(&self) -> Vec<&LayoutBox> {
        self.boxes
            .boxes_in_document_order()
            .filter(|laid| {
                self.styled
                    .node(laid.node())
                    .and_then(StyledNode::marker)
                    .is_some()
            })
            .collect()
    }

    /// The border boxes of the `<li>`s, the parents of the markers.
    fn items(&self) -> Vec<&LayoutBox> {
        self.markers()
            .into_iter()
            .map(|marker| {
                let item = self.styled.node(marker.node()).unwrap().parent().unwrap();
                self.boxes.box_of(item).expect("the item has a box")
            })
            .collect()
    }
}

fn baseline(line: &LayoutBox) -> Au {
    line.text()
        .map(|text| line.content().min_y().saturating_add(text.baseline()))
        .expect("a line")
}

#[test]
fn an_outside_marker_ends_where_the_content_starts_on_the_same_baseline() {
    let page = Page::new("<ol><li>one</li></ol>");
    let (marker, content) = (page.line("1. "), page.line("one"));
    assert_eq!(marker.content().max_x(), content.content().min_x());
    assert_eq!(baseline(marker), baseline(content));
}

#[test]
fn an_outside_marker_takes_no_room_in_its_item() {
    let listed = Page::new("<ol><li>one</li></ol>");
    let plain = Page::new("<ol style='list-style: none'><li>one</li></ol>");
    assert_eq!(listed.line("one").content(), plain.line("one").content());
}

#[test]
fn the_marker_follows_a_first_child_block_down() {
    let page = Page::new("<ol><li><p style='font-size: 32px; margin: 10px 0'>one</p></li></ol>");
    assert_eq!(baseline(page.line("1. ")), baseline(page.line("one")));
}

#[test]
fn an_item_with_no_line_still_takes_one() {
    let page = Page::new("<ul><li></li><li></li></ul>");
    let items = page.items();
    assert!(!items[0].content().size().height().is_zero());
    assert_eq!(items[1].content().min_y(), items[0].content().max_y());
}

#[test]
fn a_shape_sits_left_of_its_item_inside_the_line() {
    let page = Page::new("<ul><li>one</li></ul>");
    let marker = page.markers()[0].content();
    let content = page.line("one").content();
    assert!(marker.max_x() < content.min_x());
    assert!(marker.min_y() > content.min_y() && marker.max_y() < content.max_y());
}

#[test]
fn an_inside_marker_pushes_the_text_along() {
    for body in [
        "<ol style='list-style-position: inside'><li>one</li></ol>",
        "<ul style='list-style-position: inside'><li>one</li></ul>",
    ] {
        let page = Page::new(body);
        let marker = page.markers()[0].content();
        let text = page.line("one").content();
        assert_eq!(marker.min_x(), page.items()[0].content().min_x(), "{body}");
        assert!(text.min_x() >= marker.max_x(), "{body}");
    }
}

#[test]
fn only_an_inside_marker_widens_a_shrink_to_fit_box() {
    let width = |position: &str| {
        let page = Page::new(&format!(
            "<div style='display: inline-block; list-style-position: {position}'>\
             <ol style='margin: 0; padding: 0'><li>one</li></ol></div>"
        ));
        page.items()[0].content().size().width()
    };
    assert!(width("inside") > width("outside"));
}

#[test]
fn the_built_in_summary_reads_after_its_triangle() {
    let page = Page::new("<details></details>");
    assert!(page.line("Details").content().min_x() > page.markers()[0].content().max_x());
}

#[test]
fn a_long_deep_list_is_numbered_without_recursion() {
    let items = "<li>x".repeat(20_000);
    let page = Page::new(&format!("<ol>{items}</ol>"));
    assert_eq!(page.markers().len(), 20_000);
    let nested = "<ul><li>".repeat(500);
    assert_eq!(Page::new(&nested).markers().len(), 500);
}
