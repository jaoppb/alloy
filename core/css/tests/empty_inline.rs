//! An inline box with no content has a position and moves nothing else (#371):
//! a section link needs somewhere to scroll to.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use css::{
    BlockLayout, CascadeResolver, DomSnapshot, LayoutBox, LayoutBoxTree, LayoutEngine, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::{Au, Rect};

fn lay_out(body: &str) -> (DomSnapshot, LayoutBoxTree) {
    let markup = format!("<!doctype html><html><body style='margin:0'>{body}</body></html>");
    let tree = dom::parse(&markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let styled = UaCascade::new()
        .resolve(&dom, &collect_style_sheets(&dom))
        .unwrap();
    let viewport = ViewportConstraints::new(
        Au::from_whole_px(400).unwrap(),
        Au::from_whole_px(300).unwrap(),
    );
    let boxes = BlockLayout::monospace().layout(&styled, &viewport).unwrap();
    (dom, boxes)
}

fn is_mark(dom: &DomSnapshot, laid_out: &LayoutBox) -> bool {
    dom.node(laid_out.node())
        .is_some_and(|node| node.attribute("data-mark").is_some())
}

/// Every box but the marks', by content so that the marks' own snapshot ids do
/// not count.
fn others(body: &str) -> Vec<(Rect, Option<String>)> {
    let (dom, boxes) = lay_out(body);
    boxes
        .boxes_in_document_order()
        .filter(|laid_out| !is_mark(&dom, laid_out))
        .map(|laid_out| {
            let text = laid_out.text().map(|text| text.as_str().to_owned());
            (laid_out.margin_box(), text)
        })
        .collect()
}

fn marks(body: &str) -> Vec<Rect> {
    let (dom, boxes) = lay_out(body);
    boxes
        .boxes_in_document_order()
        .filter(|laid_out| is_mark(&dom, laid_out))
        .map(LayoutBox::border_box)
        .collect()
}

const MARK: &str = "<a data-mark></a>";
/// Splits the text nodes as [`MARK`] does, and generates nothing.
const HIDDEN: &str = "<a style='display:none'></a>";

/// Fixtures with `@` where an empty element goes.
const FIXTURES: [&str; 8] = [
    "<div style='margin:10px 0'>one</div>@<div style='margin:20px 0'>two</div>",
    "<div style='margin:10px 0'></div><div style='margin:10px 0'>@</div><p>text</p>",
    "<div>@</div>",
    "<p>@Heading words</p>",
    "<p>one @<br>@two</p>",
    "<p style='width:60px'>aaaa @bbbb cccc@</p>",
    "<p style='width:130px;text-align:justify'>aa @bb cc dd ee ff gg</p>",
    "<p style='text-align:right'><span>@</span></p>",
];

#[test]
fn an_empty_inline_box_moves_no_other_box() {
    for fixture in FIXTURES {
        let with = others(&fixture.replace('@', MARK));
        let without = others(&fixture.replace('@', HIDDEN));

        // An element holding only the mark gains a box of its own, the mark's.
        let kept: Vec<_> = with
            .iter()
            .filter(|(area, _)| !area.size().is_empty() || without.iter().any(|(a, _)| a == area))
            .cloned()
            .collect();
        assert_eq!(kept, without, "{fixture}");
    }
}

#[test]
fn an_empty_inline_box_is_a_zero_size_box_on_its_line() {
    for fixture in FIXTURES {
        let found = marks(&fixture.replace('@', MARK));

        assert!(!found.is_empty(), "{fixture}");
        assert!(found.iter().all(|area| area.size().is_empty()), "{fixture}");
    }
}

#[test]
fn a_mark_sits_at_the_top_of_the_line_of_what_follows_it() {
    let body = format!(
        "<div style='height:100px'></div><p style='margin:0;width:60px'>aaaa {MARK}bbbb</p>"
    );
    let (dom, boxes) = lay_out(&body);
    let second_line = boxes
        .boxes_in_document_order()
        .find(|laid_out| laid_out.text().is_some_and(|text| text.as_str() == "bbbb"))
        .unwrap();
    let mark = boxes
        .boxes_in_document_order()
        .find(|laid_out| is_mark(&dom, laid_out))
        .unwrap();

    assert_eq!(
        mark.border_box().origin(),
        second_line.border_box().origin()
    );
}

#[test]
fn a_display_none_element_gets_no_box() {
    assert!(marks("<p>x<a data-mark style='display:none'></a></p>").is_empty());
}
