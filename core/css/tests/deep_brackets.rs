//! Bracket nesting costs heap and linear time, never stack (issue #191): no
//! depth is refused, so hostile nesting reaches the tokenizer, the selector and
//! value parsers, `var()` substitution and the cascade. A stack overflow aborts
//! the process without a chance to trap it, hence the small stacks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use css::{
    CascadeResolver, ComputedStyle, CssColor, NodeRef, Origin, SUPPORTED_PROPERTIES, StyleSheetSet,
    UaCascade, collect_style_sheets, parse_stylesheet, snapshot,
};
use dom::{DomTree, NodeId, TextContent};
use html::{AttributeName, AttributeValue, TagName};

const DEPTH: usize = 100_000;
const SMALL_STACK_BYTES: usize = 256 * 1024;
const RED: CssColor = CssColor::rgb(0xFF, 0x00, 0x00);
const BLUE: CssColor = CssColor::rgb(0x00, 0x00, 0xFF);

/// Every way of nesting a value, closed and left open.
const SHAPES: [(&str, &str); 8] = [
    ("(", ")"),
    ("[", "]"),
    ("{", "}"),
    ("calc(", ")"),
    ("rgb(", ")"),
    ("repeat(2, minmax(", "))"),
    ("(", ""),
    ("calc([{", ""),
];

fn nest((open, close): (&str, &str), depth: usize) -> String {
    format!("{}1px{}", open.repeat(depth), close.repeat(depth))
}

fn on_a_small_stack(run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(SMALL_STACK_BYTES)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

fn child(tree: &mut DomTree, parent: NodeId, tag: &str) -> NodeId {
    let node = tree.create_element(TagName::new(tag).unwrap()).unwrap();
    tree.append_child(parent, node).unwrap();
    node
}

/// The `<p>`'s computed style in a document holding one `<style>` per sheet and
/// the `style=` attribute `inline`, with `linked` absorbed as a subresource is.
fn paragraph_style(styles: &[&str], inline: &str, linked: &str) -> ComputedStyle {
    let mut tree = DomTree::new();
    let document = tree.document();
    let html = child(&mut tree, document, "html");
    let body = child(&mut tree, html, "body");
    for style in styles {
        let element = child(&mut tree, body, "style");
        let text = tree.create_text(TextContent::new(*style)).unwrap();
        tree.append_child(element, text).unwrap();
    }
    let paragraph = child(&mut tree, body, "p");
    tree.set_attribute(
        paragraph,
        AttributeName::new("style").unwrap(),
        AttributeValue::new(inline),
    )
    .unwrap();

    let dom = snapshot(&tree, document);
    let mut sheets: StyleSheetSet = collect_style_sheets(&dom);
    sheets.absorb(parse_stylesheet(linked, Origin::Author));
    let cascaded = UaCascade::new().resolve(&dom, &sheets).unwrap();
    let id = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(NodeRef::tag) == Some(&TagName::P))
        .unwrap();
    cascaded.node(id).unwrap().style().clone()
}

#[test]
fn a_deep_style_element_keeps_the_rules_around_it() {
    on_a_small_stack(|| {
        for shape in &SHAPES[..6] {
            let deep = format!("p {{ width: {}; color: red }}", nest(*shape, DEPTH));
            let style = paragraph_style(&[&deep, "p { background-color: blue }"], "", "");
            assert_eq!(style.color(), RED, "{shape:?}");
            assert_eq!(style.background_color(), BLUE, "{shape:?}");
        }
    });
}

#[test]
fn a_deep_style_attribute_keeps_its_other_declarations() {
    on_a_small_stack(|| {
        for shape in &SHAPES[..6] {
            let inline = format!("width: {}; color: red", nest(*shape, DEPTH));
            let style = paragraph_style(&["p { background-color: blue }"], &inline, "");
            assert_eq!(style.color(), RED, "{shape:?}");
            assert_eq!(style.background_color(), BLUE, "{shape:?}");
        }
    });
}

#[test]
fn a_deep_linked_sheet_is_read() {
    on_a_small_stack(|| {
        for shape in &SHAPES[..6] {
            let linked = format!("p {{ width: {}; color: red }}", nest(*shape, DEPTH));
            assert_eq!(paragraph_style(&[], "", &linked).color(), RED, "{shape:?}");
        }
    });
}

#[test]
fn an_unclosed_deep_source_costs_only_what_it_swallows() {
    on_a_small_stack(|| {
        for shape in &SHAPES[6..] {
            let deep = format!("p {{ width: {}; color: red }}", nest(*shape, DEPTH));
            let inline = format!("width: {}; color: red", nest(*shape, DEPTH));
            let style = paragraph_style(&[&deep, "p { color: blue }"], &inline, &deep);
            assert_eq!(style.color(), BLUE, "{shape:?}");
        }
    });
}

#[test]
fn a_deep_custom_property_survives_var_substitution() {
    on_a_small_stack(|| {
        // Within the substitution's expansion cap, so the value parser reads
        // the substituted text; past it, the declaration is merely invalid.
        for depth in [5_000, DEPTH] {
            for shape in &SHAPES {
                let sheet = format!(
                    "p {{ --deep: {}; width: var(--deep); margin: var(--none, {}); color: red }}",
                    nest(*shape, depth),
                    nest(*shape, depth),
                );
                let closed = !shape.1.is_empty();
                let style = paragraph_style(&[&sheet, "p { background-color: blue }"], "", "");
                assert_eq!(style.color() == RED, closed, "{shape:?}");
                assert_eq!(style.background_color(), BLUE, "{shape:?}");
            }
        }
    });
}

#[test]
fn every_property_reads_a_deep_value() {
    on_a_small_stack(|| {
        for shape in &SHAPES {
            let value = nest(*shape, 2_000);
            let declarations: String = SUPPORTED_PROPERTIES
                .iter()
                .flat_map(|property| [property, ": ", &value, ";"])
                .collect();
            let sheet = format!("p {{ {declarations} }}");
            paragraph_style(&[&sheet], "", "");
        }
    });
}

#[test]
fn deep_selectors_and_preludes_are_skipped() {
    on_a_small_stack(|| {
        for shape in &SHAPES {
            let deep = nest(*shape, DEPTH);
            for prelude in [
                ":not",
                "p:nth-child",
                "[a=",
                "@media ",
                "@media all and ",
                "@x ",
            ] {
                let sheet = format!("{prelude}{deep} {{ color: blue }} p {{ color: red }}");
                let color = paragraph_style(&[&sheet], "", &sheet).color();
                // An unclosed shape swallows the rest of the sheet.
                assert!(shape.1.is_empty() || color == RED, "{prelude}{shape:?}");
            }
        }
    });
}

fn fastest_read(depth: usize) -> Duration {
    let shapes: Vec<String> = SHAPES
        .iter()
        .map(|shape| {
            let deep = nest(*shape, depth);
            format!("p {{ --a: {deep}; width: var(--a); grid-template-columns: {deep} }}")
        })
        .collect();
    (0..3)
        .map(|_| {
            let start = Instant::now();
            for sheet in &shapes {
                paragraph_style(&[sheet], "", "");
            }
            start.elapsed()
        })
        .min()
        .unwrap()
}

#[test]
fn reading_time_grows_linearly_with_depth() {
    let shallow = fastest_read(DEPTH / 10);
    let deep = fastest_read(DEPTH);
    // Ten times the depth: linear is about 10x, quadratic about 100x.
    assert!(deep < shallow * 40, "{shallow:?} then {deep:?}");
}
