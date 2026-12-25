//! `min-width` / `max-width` / `min-height` / `max-height` on blocks and
//! inline-blocks (CSS 2.2 §10.4, §10.7). Flex items are in `flexbox.rs`,
//! replaced boxes in `replaced_sizing.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use css::{
    BlockLayout, CascadeResolver, DomSnapshot, LayoutBox, LayoutBoxTree, LayoutEngine, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::Au;

struct Laid {
    dom: DomSnapshot,
    boxes: LayoutBoxTree,
}

impl Laid {
    /// `body` laid out in a body with no margin at an 800×600 viewport.
    fn body(body: &str) -> Self {
        let markup = format!(
            "<!doctype html><html><head><style>body {{ margin: 0 }}</style></head><body>{body}</body></html>"
        );
        let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
        let dom = snapshot(&tree, tree.document());
        let sheets = collect_style_sheets(&dom).expect("the fixture's CSS is readable");
        let styled = UaCascade::new()
            .resolve(&dom, &sheets)
            .expect("the cascade resolves");
        let viewport = ViewportConstraints::new(px(800), px(600));
        let boxes = BlockLayout::monospace()
            .layout(&styled, &viewport)
            .expect("layout succeeds");
        Self { dom, boxes }
    }

    fn boxed(&self, id: &str) -> &LayoutBox {
        let node = self
            .dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
            .unwrap_or_else(|| panic!("no element with id=\"{id}\""));
        self.boxes
            .box_of(node)
            .unwrap_or_else(|| panic!("no box for id=\"{id}\""))
    }

    fn width(&self, id: &str) -> i32 {
        whole_px(self.boxed(id).border_box().size().width())
    }

    fn height(&self, id: &str) -> i32 {
        whole_px(self.boxed(id).border_box().size().height())
    }

    fn top(&self, id: &str) -> i32 {
        whole_px(self.boxed(id).border_box().min_y())
    }
}

const fn px(value: i32) -> Au {
    Au::from_whole_px(value).unwrap()
}

const fn whole_px(value: Au) -> i32 {
    value.raw().checked_div(px(1).raw()).unwrap()
}

fn width_of(style: &str) -> i32 {
    Laid::body(&format!("<div id=a style='{style}'>text</div>")).width("a")
}

fn height_of(style: &str) -> i32 {
    Laid::body(&format!("<div id=a style='{style}'>text</div>")).height("a")
}

#[test]
fn max_width_caps_an_auto_and_a_declared_width() {
    assert_eq!(width_of("max-width:50px"), 50);
    assert_eq!(width_of("max-width:300px"), 300);
    assert_eq!(width_of("width:500px;max-width:300px"), 300);
}

#[test]
fn min_width_raises_a_width_and_wins_over_max_width() {
    assert_eq!(width_of("width:50px;min-width:300px"), 300);
    assert_eq!(width_of("min-width:200px;max-width:100px"), 200);
}

#[test]
fn a_percentage_width_constraint_resolves_against_the_containing_block() {
    let laid = Laid::body("<div style='width:400px'><div id=a style='max-width:50%'></div></div>");
    assert_eq!(laid.width("a"), 200);
}

#[test]
fn a_border_box_constraint_includes_padding_and_border() {
    let style = "box-sizing:border-box;max-width:100px;padding:10px;border:2px solid";
    assert_eq!(width_of(style), 100);
    assert_eq!(width_of("max-width:100px;padding:10px"), 120);
}

#[test]
fn height_constraints_clamp_auto_and_declared_heights() {
    assert_eq!(height_of("min-height:150px"), 150);
    assert_eq!(height_of("height:100px;max-height:10px"), 10);
    assert_eq!(height_of("height:10px;min-height:40px"), 40);
    assert_eq!(height_of("max-height:5px"), 5);
    assert_eq!(height_of("min-height:40px;max-height:20px"), 40);
}

#[test]
fn a_percentage_height_constraint_against_an_indefinite_height_is_ignored() {
    assert_eq!(height_of("min-height:50%;height:10px"), 10);
    assert_eq!(height_of("max-height:1%;height:10px"), 10);
}

#[test]
fn a_min_height_that_does_not_bind_lets_the_last_childs_margin_out() {
    let laid = Laid::body(
        "<div id=a style='min-height:5px'><div style='height:10px;margin-bottom:20px'></div></div>\
         <div id=b>x</div>",
    );
    assert_eq!(laid.height("a"), 10);
    assert_eq!(laid.top("b"), 30);
}

#[test]
fn a_min_height_that_binds_drops_the_last_childs_margin() {
    let laid = Laid::body(
        "<div id=a style='min-height:50px'><div style='height:20px;margin-bottom:16px'></div></div>\
         <div id=b>x</div>",
    );
    assert_eq!(laid.height("a"), 50);
    assert_eq!(laid.top("b"), 50);
}

#[test]
fn an_inline_block_is_shrunk_to_fit_inside_its_constraints() {
    let shrink = |style: &str| {
        Laid::body(&format!(
            "<span id=a style='display:inline-block;{style}'>ab</span>"
        ))
        .width("a")
    };
    assert_eq!(shrink("min-width:100px"), 100);
    assert_eq!(shrink("max-width:10px"), 10);
}

#[test]
fn a_shrink_to_fit_parent_measures_its_childs_constraints() {
    let around = |style: &str| {
        Laid::body(&format!(
            "<span id=a style='display:inline-block'><div style='{style}'>ab</div></span>"
        ))
        .width("a")
    };
    assert_eq!(around("min-width:100px"), 100);
    assert_eq!(around("width:300px;max-width:40px"), 40);
    assert_eq!(around("max-width:50%"), around(""));
}
