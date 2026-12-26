//! Cost and equivalence proofs for stretched flex items (issue #165): nesting
//! must not multiply layouts, and skipping or remembering one must not move a
//! box. Layouts are counted through the text measurer, not timed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use css::{
    BlockLayout, CascadeResolver, ComputedText, CssError, DomSnapshot, LayoutBox, LayoutBoxTree,
    LayoutEngine, MonospaceMetrics, Origin, ShapedText, TextMeasurer, TextRun, UaCascade,
    ViewportConstraints, parse_stylesheet, snapshot,
};
use graphics::Au;

#[derive(Default)]
struct CountingMetrics {
    calls: AtomicUsize,
}

impl TextMeasurer for CountingMetrics {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        MonospaceMetrics::new().measure(run, style)
    }
}

struct Laid {
    dom: DomSnapshot,
    boxes: LayoutBoxTree,
    measures: usize,
}

impl Laid {
    fn of(tree: &dom::DomTree, source: &str) -> Self {
        let dom = snapshot(tree, tree.document());
        let sheet = parse_stylesheet(source, Origin::Author);
        let styled = UaCascade::new()
            .resolve(&dom, &sheet)
            .expect("cascade resolves");
        let metrics = Arc::new(CountingMetrics::default());
        let viewport = ViewportConstraints::new(au(800), au(600));
        let boxes = BlockLayout::new(Arc::clone(&metrics))
            .layout(&styled, &viewport)
            .expect("layout succeeds");
        let measures = metrics.calls.load(Ordering::Relaxed);
        Self {
            dom,
            boxes,
            measures,
        }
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

    fn height(&self, id: &str) -> Au {
        self.boxed(id).content().size().height()
    }

    /// How far `id`'s top sits below `container`'s.
    fn drop_of(&self, id: &str, container: &str) -> Au {
        self.boxed(id)
            .content()
            .min_y()
            .saturating_sub(self.boxed(container).content().min_y())
    }
}

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

fn element(tree: &mut dom::DomTree, parent: dom::NodeId, tag: &str, id: &str) -> dom::NodeId {
    let node = tree
        .create_element(html::TagName::new(tag).unwrap())
        .unwrap();
    tree.append_child(parent, node).unwrap();
    tree.set_attribute(
        node,
        html::AttributeName::new("id").unwrap(),
        html::AttributeValue::new(id),
    )
    .unwrap();
    node
}

fn class(tree: &mut dom::DomTree, node: dom::NodeId, name: &str) {
    tree.set_attribute(
        node,
        html::AttributeName::new("class").unwrap(),
        html::AttributeValue::new(name),
    )
    .unwrap();
}

fn text(tree: &mut dom::DomTree, parent: dom::NodeId, content: &str) {
    let node = tree.create_text(dom::TextContent::new(content)).unwrap();
    tree.append_child(parent, node).unwrap();
}

const LEVELS: usize = 25;

/// `LEVELS` nested rows, each holding one glyph before the next row; with
/// `Sibling::Taller`, each also holds a taller box, so every stretch changes
/// the height.
fn nested_rows(sibling: Sibling) -> dom::DomTree {
    let mut tree = dom::DomTree::new();
    let mut parent = tree.document();
    for level in 0..LEVELS {
        parent = element(&mut tree, parent, "div", &format!("row{level}"));
        class(&mut tree, parent, "row");
        let label = element(&mut tree, parent, "div", &format!("label{level}"));
        text(&mut tree, label, "x");
        sibling.add(&mut tree, parent, level);
    }
    tree
}

#[derive(Clone, Copy)]
enum Sibling {
    None,
    Taller,
}

impl Sibling {
    fn add(self, tree: &mut dom::DomTree, parent: dom::NodeId, level: usize) {
        if matches!(self, Self::None) {
            return;
        }
        let tall = element(tree, parent, "div", &format!("tall{level}"));
        class(tree, tall, "tall");
    }
}

#[test]
fn an_item_already_at_the_line_height_is_laid_out_once() {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    let row = element(&mut tree, document, "div", "row");
    let item = element(&mut tree, row, "div", "item");
    text(&mut tree, item, "x");

    let stretched = Laid::of(&tree, "#row { display: flex; }");
    let unstretched = Laid::of(&tree, "#row { display: flex; align-items: flex-start; }");

    assert_eq!(stretched.measures, unstretched.measures);
    assert_eq!(stretched.height("item"), unstretched.height("item"));
}

#[test]
fn deeply_nested_flex_rows_are_laid_out_in_linear_time() {
    let tree = nested_rows(Sibling::None);

    let stretched = Laid::of(&tree, ".row { display: flex; }");
    let unstretched = Laid::of(&tree, ".row { display: flex; align-items: flex-start; }");

    assert_eq!(stretched.measures, unstretched.measures);
}

#[test]
fn a_taller_sibling_at_every_level_stays_polynomial() {
    let tree = nested_rows(Sibling::Taller);

    // Each level is taller than the one inside it, so every item is stretched.
    let mut source = String::from(".row { display: flex; } .tall { width: 1px; height: 10px; }");
    for level in 0..LEVELS {
        let height = 10 * (LEVELS - level);
        write!(source, "#tall{level} {{ height: {height}px; }}").unwrap();
    }
    let laid = Laid::of(&tree, &source);

    assert!(
        laid.measures <= LEVELS * LEVELS,
        "{} measurements for {LEVELS} levels",
        laid.measures
    );
    assert_eq!(laid.height("row1"), au(250));
    assert_eq!(laid.height("label24"), au(250));
}

#[test]
fn percentage_offsets_still_resolve_against_an_unchanged_stretched_height() {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    let row = element(&mut tree, document, "div", "row");
    let item = element(&mut tree, row, "div", "item");
    let wrapper = element(&mut tree, item, "span", "wrapper");
    let moved = element(&mut tree, wrapper, "span", "moved");
    class(&mut tree, moved, "moved");
    text(&mut tree, moved, "x");
    let block = element(&mut tree, item, "div", "block");
    class(&mut tree, block, "moved");
    text(&mut tree, block, "x");

    let laid = Laid::of(
        &tree,
        "#row { display: flex; } .moved { position: relative; top: 50%; }",
    );
    let still = Laid::of(&tree, "#row { display: flex; }");

    let half = Au::from_raw(still.height("item").raw() / 2);
    assert_eq!(
        laid.drop_of("block", "item"),
        still.drop_of("block", "item").saturating_add(half)
    );
}

#[test]
fn an_offset_box_inside_an_inline_box_resolves_against_the_stretched_height() {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    let row = element(&mut tree, document, "div", "row");
    let item = element(&mut tree, row, "div", "item");
    let wrapper = element(&mut tree, item, "span", "wrapper");
    let block = element(&mut tree, wrapper, "div", "block");
    class(&mut tree, block, "moved");
    text(&mut tree, block, "x");

    let laid = Laid::of(
        &tree,
        "#row { display: flex; } .moved { position: relative; top: 50%; }",
    );
    let still = Laid::of(&tree, "#row { display: flex; }");

    let half = Au::from_raw(still.height("item").raw() / 2);
    assert_eq!(
        laid.drop_of("block", "item"),
        still.drop_of("block", "item").saturating_add(half)
    );
}

#[test]
fn an_offset_item_under_a_restretched_ancestor_follows_the_new_height() {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    let outer = element(&mut tree, document, "div", "outer");
    let inner = element(&mut tree, outer, "div", "inner");
    let item = element(&mut tree, inner, "div", "item");
    text(&mut tree, item, "x");
    element(&mut tree, outer, "div", "tall");

    let laid = Laid::of(
        &tree,
        "#outer, #inner { display: flex; } #tall { width: 1px; height: 100px; }
         #item { position: relative; top: 50%; align-self: flex-start; }",
    );

    assert_eq!(laid.drop_of("item", "inner"), au(50));
}

#[test]
fn a_column_item_at_the_line_height_still_resolves_percentages_against_it() {
    let mut tree = dom::DomTree::new();
    let document = tree.document();
    let row = element(&mut tree, document, "div", "row");
    let column = element(&mut tree, row, "div", "column");
    element(&mut tree, column, "div", "first");
    element(&mut tree, column, "div", "last");

    let laid = Laid::of(
        &tree,
        "#row { display: flex; } #column { display: flex; flex-direction: column; }
         #first, #last { flex-basis: 40px; } #first { max-height: 25%; }",
    );

    assert_eq!(laid.height("column"), au(80));
    assert_eq!(laid.height("first"), au(20));
}

#[test]
fn text_beside_every_nested_row_is_measured_once_per_level() {
    let mut tree = dom::DomTree::new();
    let mut parent = tree.document();
    for level in 0..LEVELS {
        parent = element(&mut tree, parent, "div", &format!("row{level}"));
        class(&mut tree, parent, "row");
        text(&mut tree, parent, "x");
    }

    let laid = Laid::of(&tree, ".row { display: flex; flex-grow: 1; }");

    assert!(
        laid.measures <= LEVELS * LEVELS,
        "{} measurements for {LEVELS} levels",
        laid.measures
    );
}

/// Measurements stay proportional to the depth: each level holds one glyph, so
/// a layout that doubled per level would need millions.
fn assert_linear(source: &str, levels: &[&str]) {
    let mut tree = dom::DomTree::new();
    let mut parent = tree.document();
    for (level, kind) in levels.iter().cycle().take(LEVELS).enumerate() {
        parent = element(&mut tree, parent, "div", &format!("level{level}"));
        class(&mut tree, parent, kind);
        text(&mut tree, parent, "x");
    }

    let laid = Laid::of(&tree, source);

    assert!(
        laid.measures <= 8 * LEVELS,
        "{} measurements for {LEVELS} levels of {levels:?}",
        laid.measures
    );
}

const KINDS: &str = ".row { display: flex; } .column { display: flex; flex-direction: column; } \
                     .start { display: flex; flex-direction: column; align-items: flex-start; } \
                     .atom { display: inline-block; }";

#[test]
fn nested_content_sized_containers_are_measured_in_linear_time() {
    assert_linear(KINDS, &["row"]);
    assert_linear(KINDS, &["column"]);
    assert_linear(KINDS, &["start"]);
    assert_linear(KINDS, &["atom"]);
    assert_linear(KINDS, &["row", "atom"]);
    assert_linear(KINDS, &["row", "atom", "column", "start"]);
}

#[test]
fn nested_clamped_containers_stay_polynomial() {
    let mut tree = dom::DomTree::new();
    let mut parent = tree.document();
    for level in 0..LEVELS {
        parent = element(&mut tree, parent, "div", &format!("level{level}"));
        class(&mut tree, parent, "column");
        text(&mut tree, parent, "x");
    }

    let laid = Laid::of(
        &tree,
        ".column { display: flex; flex-direction: column; min-height: 2000px; }",
    );

    assert!(
        laid.measures <= LEVELS * LEVELS,
        "{} measurements for {LEVELS} levels",
        laid.measures
    );
}
