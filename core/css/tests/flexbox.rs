//! Rectangle proofs for Flexbox (v0.5 B4, CSS Flexbox L1 §9): one proof per
//! property named in the phase's `Definition of Done`. Every fixture uses
//! `div` elements (the UA sheet makes them `display: block` with zero margin)
//! sized with plain pixel lengths, so the expected positions below are exact
//! integer arithmetic, never text measurement — the last section aside, which
//! lays out parsed, indented markup with the text in it (issue #234).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use css::{
    BlockLayout, CascadeResolver, DomSnapshot, LayoutBox, LayoutEngine, Origin, SnapshotId,
    UaCascade, ViewportConstraints, collect_style_sheets, parse_stylesheet, snapshot,
};
use graphics::Au;

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

fn element(tree: &mut dom::DomTree, parent: dom::NodeId, id: &str) -> dom::NodeId {
    let node = tree
        .create_element(html::TagName::new("div").unwrap())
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

fn layout_boxes(tree: &dom::DomTree, root: dom::NodeId, source: &str) -> css::LayoutBoxTree {
    let dom = snapshot(tree, root);
    let sheet = parse_stylesheet(source, Origin::Author);
    let styled = UaCascade::new()
        .resolve(&dom, &sheet)
        .expect("cascade resolves");
    BlockLayout::monospace()
        .layout(&styled, &ViewportConstraints::new(au(800), au(600)))
        .expect("layout succeeds")
}

fn find(dom: &DomSnapshot, id: &str) -> SnapshotId {
    dom.nodes_in_document_order()
        .find(|&node| dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
        .unwrap_or_else(|| panic!("no element with id=\"{id}\""))
}

fn box_of<'a>(boxes: &'a css::LayoutBoxTree, dom: &DomSnapshot, id: &str) -> &'a LayoutBox {
    boxes
        .box_of(find(dom, id))
        .unwrap_or_else(|| panic!("no box for id=\"{id}\""))
}

// ---- flex-direction ----------------------------------------------------------

#[test]
fn flex_direction_row_spreads_items_along_x_and_column_along_y() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let row = element(&mut tree, root, "row");
    element(&mut tree, row, "row-a");
    element(&mut tree, row, "row-b");
    let column = element(&mut tree, root, "column");
    element(&mut tree, column, "column-a");
    element(&mut tree, column, "column-b");

    let source = "
        #row { display: flex; flex-direction: row; width: 300px; }
        #row-a, #row-b { width: 50px; height: 20px; }
        #column { display: flex; flex-direction: column; width: 300px; }
        #column-a, #column-b { width: 50px; height: 20px; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    let row_a = box_of(&boxes, &dom, "row-a").content();
    let row_b = box_of(&boxes, &dom, "row-b").content();
    assert_eq!(
        row_a.min_y(),
        row_b.min_y(),
        "row keeps both items on the same cross line"
    );
    assert!(row_a.min_x() < row_b.min_x(), "row spreads items along x");

    let column_a = box_of(&boxes, &dom, "column-a").content();
    let column_b = box_of(&boxes, &dom, "column-b").content();
    assert_eq!(
        column_a.min_x(),
        column_b.min_x(),
        "column keeps both items at the same cross start"
    );
    assert!(
        column_a.min_y() < column_b.min_y(),
        "column spreads items along y"
    );
}

// ---- flex-wrap -----------------------------------------------------------------

#[test]
fn flex_wrap_breaks_a_line_that_nowrap_would_overflow() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let single = element(&mut tree, root, "single");
    element(&mut tree, single, "single-a");
    element(&mut tree, single, "single-b");
    let wrapped = element(&mut tree, root, "wrapped");
    element(&mut tree, wrapped, "wrapped-a");
    element(&mut tree, wrapped, "wrapped-b");

    let source = "
        #single { display: flex; flex-wrap: nowrap; width: 100px; }
        #single-a, #single-b { width: 60px; height: 20px; }
        #wrapped { display: flex; flex-wrap: wrap; width: 100px; }
        #wrapped-a, #wrapped-b { width: 60px; height: 20px; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    let single_a = box_of(&boxes, &dom, "single-a").content();
    let single_b = box_of(&boxes, &dom, "single-b").content();
    assert_eq!(
        single_a.min_y(),
        single_b.min_y(),
        "nowrap keeps both 60px items on one line even though 120px overflows the 100px container"
    );

    let wrapped_a = box_of(&boxes, &dom, "wrapped-a").content();
    let wrapped_b = box_of(&boxes, &dom, "wrapped-b").content();
    assert!(
        wrapped_b.min_y() > wrapped_a.min_y(),
        "wrap breaks the second 60px item onto a new line"
    );
    assert_eq!(
        wrapped_a.min_x(),
        wrapped_b.min_x(),
        "each wrapped line starts again from the main-start"
    );
}

// ---- justify-content -------------------------------------------------------

#[test]
fn justify_content_distributes_free_main_axis_space_six_ways() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    for id in ["start", "end", "center", "between", "around", "evenly"] {
        let container = element(&mut tree, root, id);
        element(&mut tree, container, &format!("{id}-a"));
        element(&mut tree, container, &format!("{id}-b"));
    }

    // Two 50px items in a 300px row leave 200px of free space.
    let source = "
        #start, #end, #center, #between, #around, #evenly { display: flex; width: 300px; }
        #start-a, #start-b, #end-a, #end-b, #center-a, #center-b,
        #between-a, #between-b, #around-a, #around-b, #evenly-a, #evenly-b { width: 50px; }
        #start { justify-content: flex-start; }
        #end { justify-content: flex-end; }
        #center { justify-content: center; }
        #between { justify-content: space-between; }
        #around { justify-content: space-around; }
        #evenly { justify-content: space-evenly; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);
    let min_x = |id: &str| box_of(&boxes, &dom, id).content().min_x();

    assert_eq!(
        (min_x("start-a"), min_x("start-b")),
        (au(0), au(50)),
        "flex-start packs at the start"
    );
    assert_eq!(
        (min_x("end-a"), min_x("end-b")),
        (au(200), au(250)),
        "flex-end packs all 200px before the items"
    );
    assert_eq!(
        (min_x("center-a"), min_x("center-b")),
        (au(100), au(150)),
        "center splits the 200px evenly"
    );
    assert_eq!(
        (min_x("between-a"), min_x("between-b")),
        (au(0), au(250)),
        "space-between puts the whole 200px gap between the two items"
    );
    assert_eq!(
        (min_x("around-a"), min_x("around-b")),
        (au(50), au(200)),
        "space-around gives the two ends a half share (50px) and the one gap a full share (100px)"
    );
    // 200px = 12800 raw `Au` units split into three shares of 12800/3: the
    // distributor works in raw units, not whole pixels, so the shares are
    // 4267, 4267 and 4266 (remainder handed out first, CSS Flexbox L1 §9.4).
    assert_eq!(
        (min_x("evenly-a"), min_x("evenly-b")),
        (Au::from_raw(4267), Au::from_raw(4267 + 3200 + 4267)),
        "space-evenly splits 200px into three equal ~66.67px shares"
    );
}

// ---- align-items --------------------------------------------------------------

#[test]
fn align_items_positions_a_shorter_item_on_the_cross_axis() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    for id in ["stretch", "start", "center"] {
        let container = element(&mut tree, root, id);
        element(&mut tree, container, &format!("{id}-item"));
    }

    let source = "
        #stretch, #start, #center { display: flex; width: 100px; height: 100px; }
        #start-item, #center-item { width: 50px; height: 20px; }
        #stretch-item { width: 50px; }
        #stretch { align-items: stretch; }
        #start { align-items: flex-start; }
        #center { align-items: center; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    // The three containers are themselves ordinary block siblings stacked
    // vertically, so every item's absolute `min_y` carries its own
    // container's top offset — measure relative to that, not to the page.
    let relative_top = |container: &str, item: &str| {
        let container_top = box_of(&boxes, &dom, container).content().min_y();
        let item_top = box_of(&boxes, &dom, item).content().min_y();
        item_top
            .checked_sub(container_top)
            .expect("item sits at or below its container's top")
    };

    // `align-items: stretch` only stretches an item whose own cross-size
    // property (`height`, on a row) is `auto` (CSS Flexbox L1 §8.3) — hence
    // no `height` on `#stretch-item`, unlike its siblings below.
    assert_eq!(relative_top("stretch", "stretch-item"), au(0));
    assert_eq!(
        box_of(&boxes, &dom, "stretch-item")
            .content()
            .size()
            .height(),
        au(100),
        "stretch fills the 100px cross size"
    );

    assert_eq!(relative_top("start", "start-item"), au(0));
    assert_eq!(
        box_of(&boxes, &dom, "start-item").content().size().height(),
        au(20),
        "flex-start keeps the item's own 20px height"
    );

    assert_eq!(
        relative_top("center", "center-item"),
        au(40),
        "center splits the 80px of leftover cross space evenly"
    );
}

// ---- align-self -----------------------------------------------------------

#[test]
fn align_self_overrides_align_items_for_one_item() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let container = element(&mut tree, root, "container");
    element(&mut tree, container, "plain");
    element(&mut tree, container, "overridden");

    let source = "
        #container { display: flex; align-items: flex-start; width: 100px; height: 100px; }
        #plain, #overridden { width: 50px; height: 20px; }
        #overridden { align-self: center; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    assert_eq!(
        box_of(&boxes, &dom, "plain").content().min_y(),
        au(0),
        "no align-self defers to the container"
    );
    assert_eq!(
        box_of(&boxes, &dom, "overridden").content().min_y(),
        au(40),
        "align-self: center overrides the container's flex-start for this one item"
    );
}

// ---- align-content --------------------------------------------------------

#[test]
fn align_content_distributes_leftover_cross_space_across_lines() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let container = element(&mut tree, root, "container");
    element(&mut tree, container, "line-one");
    element(&mut tree, container, "line-two");

    // width: 60px + wrap forces the two 60px items onto two lines, each 20px
    // tall; height: 200px leaves 160px of leftover cross space across them.
    let source = "
        #container {
            display: flex;
            flex-wrap: wrap;
            align-content: center;
            width: 60px;
            height: 200px;
        }
        #line-one, #line-two { width: 60px; height: 20px; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    let line_one = box_of(&boxes, &dom, "line-one").content();
    let line_two = box_of(&boxes, &dom, "line-two").content();

    assert_eq!(
        line_one.min_y(),
        au(80),
        "center pushes the two 20px lines down by half of the 160px leftover"
    );
    assert_eq!(
        line_two.min_y(),
        au(100),
        "the second line starts right after the first, no extra gap for center"
    );
}

// ---- flex-grow / flex-shrink ------------------------------------------------

#[test]
fn flex_grow_distributes_free_space_proportionally() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let container = element(&mut tree, root, "container");
    element(&mut tree, container, "a");
    element(&mut tree, container, "b");

    // Both items start at a 0px basis; the 300px of free space splits 1:3.
    let source = "
        #container { display: flex; width: 300px; }
        #a, #b { flex-basis: 0px; }
        #a { flex-grow: 1; }
        #b { flex-grow: 3; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    let a_width = box_of(&boxes, &dom, "a").content().size().width();
    let b_width = box_of(&boxes, &dom, "b").content().size().width();

    assert_eq!(a_width, au(75));
    assert_eq!(b_width, au(225));
}

#[test]
fn flex_shrink_takes_more_from_a_higher_factor() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let container = element(&mut tree, root, "container");
    element(&mut tree, container, "a");
    element(&mut tree, container, "b");

    // Two 80px items overflow a 100px container by 60px; shrink weights
    // (factor * basis) are 80 and 240 — a 1:3 ratio, same as the shrink.
    let source = "
        #container { display: flex; width: 100px; }
        #a, #b { flex-basis: 80px; }
        #a { flex-shrink: 1; }
        #b { flex-shrink: 3; }
    ";
    let dom = snapshot(&tree, root);
    let boxes = layout_boxes(&tree, root, source);

    let a_width = box_of(&boxes, &dom, "a").content().size().width();
    let b_width = box_of(&boxes, &dom, "b").content().size().width();

    assert_eq!(a_width, au(65), "shrinks by 15px");
    assert_eq!(b_width, au(35), "shrinks by 45px — three times as much");
}

// ---- text and white space between items (CSS Flexbox L1 §4, #234) -------------

/// `1.2 * 16px` — one line of monospace text, in `Au` raw units.
const LINE_HEIGHT: i32 = 1228;

struct Parsed {
    dom: DomSnapshot,
    boxes: css::LayoutBoxTree,
}

impl Parsed {
    /// `body` parsed as the whole page body, styled by `style`.
    fn new(style: &str, body: &str) -> Self {
        let markup = format!(
            "<!doctype html>\n<html>\n<head>\n<style>body {{ margin: 0 }} {style}</style>\n\
             </head>\n<body>\n{body}\n</body>\n</html>\n"
        );
        let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
        let dom = snapshot(&tree, tree.document());
        let sheets = collect_style_sheets(&dom);
        let styled = UaCascade::new()
            .resolve(&dom, &sheets)
            .expect("cascade resolves");
        let boxes = BlockLayout::monospace()
            .layout(&styled, &ViewportConstraints::new(au(800), au(600)))
            .expect("layout succeeds");
        Self { dom, boxes }
    }

    fn element(&self, id: &str) -> &LayoutBox {
        box_of(&self.boxes, &self.dom, id)
    }

    /// The text nodes whose text trimmed of ASCII white space is `text`.
    fn text_nodes(&self, text: &str) -> Vec<SnapshotId> {
        self.dom
            .nodes_in_document_order()
            .filter(|&node| {
                self.dom
                    .node(node)
                    .and_then(css::NodeRef::text)
                    .is_some_and(|data| data.trim_ascii() == text)
            })
            .collect()
    }

    /// The only fragment of the only text node reading `text`.
    fn text(&self, text: &str) -> &LayoutBox {
        let nodes = self.text_nodes(text);
        assert_eq!(nodes.len(), 1, "one text node reads {text:?}");
        let fragments: Vec<_> = self.boxes.fragments_of(nodes[0]).collect();
        assert_eq!(fragments.len(), 1, "{text:?} sits on one line");
        fragments[0]
    }
}

const BETWEEN: &str = "#row { display: flex; justify-content: space-between; width: 300px; }
    a { width: 50px; height: 20px; }";

#[test]
fn space_between_puts_indented_items_at_both_ends() {
    let page = Parsed::new(
        BETWEEN,
        "<div id=row>\n  <a id=first></a>\n  <a id=middle></a>\n  <a id=last></a>\n</div>",
    );

    assert_eq!(page.element("first").content().min_x(), au(0));
    assert_eq!(page.element("middle").content().min_x(), au(125));
    assert_eq!(page.element("last").content().max_x(), au(300));
}

#[test]
fn white_space_between_items_has_no_box_whatever_white_space_says() {
    for white_space in ["normal", "pre", "nowrap"] {
        let style = format!("{BETWEEN} #row {{ white-space: {white_space}; }}");
        let page = Parsed::new(
            &style,
            "<div id=row>\n  <a id=first></a>\n  <a id=last></a>\n</div>",
        );

        assert_eq!(page.element("first").content().min_x(), au(0));
        assert_eq!(page.element("last").content().max_x(), au(300));
        let row = find(&page.dom, "row");
        let children: Vec<_> = page.dom.node(row).expect("the row").children().collect();
        let boxed = children
            .iter()
            .filter(|&&child| page.boxes.box_of(child).is_some())
            .count();
        assert_eq!(boxed, 2, "only the two items have a box ({white_space})");
    }
}

#[test]
fn a_non_breaking_space_is_content_and_takes_a_slot() {
    let style = "#row { display: flex; justify-content: space-evenly; width: 300px; }
        a { width: 10px; height: 20px; }";

    let page = Parsed::new(style, "<div id=row><a id=first></a>&nbsp;<a></a></div>");

    // The no-break space is 9.6px of text, so the three slots share
    // 300 - 20 - 9.6 px over four gaps.
    assert_eq!(page.element("first").content().min_x(), Au::from_raw(4327));
}

#[test]
fn comments_and_hidden_elements_do_not_split_a_text_run() {
    let page = Parsed::new(
        BETWEEN,
        "<div id=row>\n  one<!-- note --> <span style=display:none>no</span>two\n  \
         <a id=end></a>\n</div>",
    );

    let one = page.text("one").content();
    let two = page.text("two").content();
    assert_eq!(one.min_x(), au(0));
    assert_eq!(two.min_y(), one.min_y(), "both words share the item's line");
    // 0.6 * 16px: one collapsed space. A split run would be spread apart.
    assert_eq!(two.min_x().raw() - one.max_x().raw(), 614);
    assert_eq!(page.element("end").content().max_x(), au(300));
}

#[test]
fn a_text_item_is_as_wide_as_its_text() {
    let page = Parsed::new(
        "#row { display: flex; width: 300px; } a { width: 50px; height: 20px; }",
        "<div id=row>\n  Hello world\n  <a id=after></a>\n</div>",
    );

    let text = page.text("Hello world").content();
    assert_eq!(text.size().height().raw(), LINE_HEIGHT);
    assert_eq!(page.element("after").content().min_x(), text.max_x());
}

#[test]
fn a_shrinking_text_item_stops_at_its_longest_word() {
    let page = Parsed::new(
        "#row { display: flex; width: 200px; } a { width: 200px; height: 20px; }",
        "<div id=row>\n  hi extraordinary\n  <a id=after></a>\n</div>",
    );

    let fragments: Vec<_> = page
        .boxes
        .fragments_of(page.text_nodes("hi extraordinary")[0])
        .collect();
    assert_eq!(fragments.len(), 2, "the text wraps between its words");
    let longest = fragments[1].content();
    let after = page.element("after").content();
    assert_eq!(after.min_x(), longest.max_x());
    assert_eq!(after.max_x(), au(200));
}

#[test]
fn a_column_text_item_is_as_tall_as_its_wrapped_text() {
    let page = Parsed::new(
        "#column { display: flex; flex-direction: column; width: 60px; } a { height: 20px; }",
        "<div id=column>\n  Hello world\n  <a id=after></a>\n</div>",
    );

    let after = page.element("after").content();
    assert_eq!(after.min_y().raw(), 2 * LINE_HEIGHT);
}

#[test]
fn a_column_text_item_never_shrinks_below_its_content() {
    let page = Parsed::new(
        "#column { display: flex; flex-direction: column; height: 10px; }
         a { height: 20px; }",
        "<div id=column>\n  Hello\n  <a id=after></a>\n</div>",
    );

    assert_eq!(page.element("after").content().min_y().raw(), LINE_HEIGHT);
}

#[test]
fn a_text_item_takes_the_containers_text_align_and_font_size() {
    let page = Parsed::new(
        "#column { display: flex; flex-direction: column; width: 300px; \
         text-align: right; font-size: 32px; }",
        "<div id=column>Hi</div>",
    );

    let text = page.text("Hi").content();
    assert_eq!(text.max_x(), au(300));
    // Two glyphs of 0.6 * 32px, give or take rounding; 16px ones are half that.
    assert!(text.max_x().raw() - text.min_x().raw() > au(38).raw());
}

#[test]
fn a_text_item_is_aligned_on_the_cross_axis_like_any_item() {
    let style = "#row { display: flex; align-items: flex-end; width: 300px; }
        a { width: 10px; height: 50px; }";

    let page = Parsed::new(style, "<div id=row>\n  Hello\n  <a></a>\n</div>");

    let text = page.text("Hello").content();
    assert_eq!(text.max_y(), au(50));
}

// ---- content-based sizing and the automatic minimum (issue #441) -------------

/// One glyph's advance under the monospace measurer, in `Au` raw units.
const CHAR_ADVANCE: i32 = 614;

const fn glyphs(count: i32) -> Au {
    Au::from_raw(CHAR_ADVANCE.saturating_mul(count))
}

fn width_of(page: &Parsed, id: &str) -> Au {
    page.element(id).content().size().width()
}

#[test]
fn plain_links_in_a_flex_nav_sit_side_by_side() {
    let page = Parsed::new(
        "nav { display: flex; }",
        "<nav><a id=home>Home page</a><a id=about>About us</a><a id=contact>Contact</a></nav>",
    );

    assert_eq!(width_of(&page, "home"), glyphs(9));
    assert_eq!(width_of(&page, "about"), glyphs(8));
    assert_eq!(width_of(&page, "contact"), glyphs(7));
    assert_eq!(page.element("about").content().min_x(), glyphs(9));
    assert_eq!(page.element("contact").content().min_x(), glyphs(17));
}

#[test]
fn an_item_is_as_wide_as_the_widest_thing_inside_it() {
    let page = Parsed::new(
        "#row { display: flex; } .atom { display: inline-block; width: 30px; }",
        "<div id=row>\
         <div id=blocks><div>ab</div><div><div>abcd</div></div></div>\
         <div id=atoms>ab<span class=atom></span><span class=atom></span></div>\
         <div id=flex style=display:flex><div>ab</div><div style=width:40px></div></div>\
         </div>",
    );

    assert_eq!(width_of(&page, "blocks"), glyphs(4));
    assert_eq!(width_of(&page, "atoms"), glyphs(2).saturating_add(au(60)));
    assert_eq!(width_of(&page, "flex"), glyphs(2).saturating_add(au(40)));
}

#[test]
fn items_shrink_but_not_below_their_longest_word() {
    let page = Parsed::new(
        "#row { display: flex; width: 100px; }",
        "<div id=row><div id=long>extraordinary</div><div id=short>a b c d e f g h</div></div>",
    );

    assert_eq!(width_of(&page, "long"), glyphs(13));
    assert_eq!(page.element("short").content().min_x(), glyphs(13));
    assert_eq!(
        width_of(&page, "short"),
        au(100).saturating_sub(glyphs(13)).larger(glyphs(1))
    );
}

#[test]
fn a_declared_width_or_basis_still_holds_its_longest_word() {
    let page = Parsed::new(
        "#row { display: flex; width: 300px; } #row > div { flex-basis: 10px; } \
         #capped { width: 20px; }",
        "<div id=row><div id=first>extraordinary</div><div id=capped>extraordinary</div>\
         <div id=after></div></div>",
    );

    assert_eq!(width_of(&page, "first"), glyphs(13));
    assert_eq!(
        width_of(&page, "capped"),
        au(20),
        "the floor is capped by `width`"
    );
}

#[test]
fn a_declared_min_width_or_a_scroll_container_replaces_the_automatic_minimum() {
    let page = Parsed::new(
        "#row { display: flex; width: 90px; } #row > div { flex: 0; flex-basis: 200px; } \
         #zero { min-width: 0; } #hidden { overflow: hidden; } #held { min-width: 50px; }",
        "<div id=row><div id=zero>extraordinary</div><div id=hidden>extraordinary</div>\
         <div id=held></div></div>",
    );

    assert_eq!(width_of(&page, "held"), au(50));
    assert_eq!(width_of(&page, "zero"), au(20));
    assert_eq!(width_of(&page, "hidden"), au(20));
}

#[test]
fn a_growing_item_is_never_left_below_its_longest_word() {
    let page = Parsed::new(
        "#row { display: flex; width: 200px; } #row > div { flex-basis: 0px; flex-grow: 1; }",
        "<div id=row><div id=long>extraordinary</div><div id=short>a</div></div>",
    );

    assert_eq!(width_of(&page, "long"), glyphs(13));
    assert_eq!(width_of(&page, "short"), au(200).saturating_sub(glyphs(13)));
}

#[test]
fn a_wrapping_row_breaks_between_content_sized_items() {
    let page = Parsed::new(
        "#row { display: flex; flex-wrap: wrap; width: 100px; }",
        "<div id=row><div id=first>abcdef</div><div id=second>abcdef</div></div>",
    );

    assert_eq!(page.element("second").content().min_x(), au(0));
    assert_eq!(page.element("second").content().min_y().raw(), LINE_HEIGHT);
}

#[test]
fn a_column_item_is_as_tall_as_its_content_and_does_not_shrink_below_it() {
    let page = Parsed::new(
        "#column { display: flex; flex-direction: column; height: 10px; }",
        "<div id=column><div id=first>ab</div><div id=second><div>cd</div></div></div>",
    );

    assert_eq!(
        page.element("first").content().size().height().raw(),
        LINE_HEIGHT
    );
    assert_eq!(page.element("second").content().min_y().raw(), LINE_HEIGHT);
}

#[test]
fn a_column_item_with_min_height_zero_shrinks_past_its_content() {
    let page = Parsed::new(
        "#column { display: flex; flex-direction: column; height: 10px; } \
         #column > div { min-height: 0; }",
        "<div id=column><div id=first>ab</div></div>",
    );

    assert_eq!(page.element("first").content().size().height(), au(10));
}

#[test]
fn a_column_item_that_does_not_stretch_is_as_wide_as_its_content() {
    let page = Parsed::new(
        "#column { display: flex; flex-direction: column; align-items: center; width: 300px; }",
        "<div id=column><div id=box><div>abcd</div></div>\
         <div id=wide>aaaaaaaaaa aaaaaaaaaa aaaaaaaaaa aaaaaaaaaa</div></div>",
    );

    let free = au(300).saturating_sub(glyphs(4));
    assert_eq!(width_of(&page, "box"), glyphs(4));
    assert_eq!(
        page.element("box").content().min_x(),
        Au::from_raw(free.raw() / 2)
    );
    assert_eq!(width_of(&page, "wide"), au(300), "capped by the container");
}

#[test]
fn an_inline_block_holding_a_block_shrinks_to_it() {
    let page = Parsed::new(
        ".atom { display: inline-block; }",
        "<span class=atom id=atom><div id=inner>abcd</div></span>",
    );

    assert_eq!(width_of(&page, "atom"), glyphs(4));
    assert_eq!(width_of(&page, "inner"), glyphs(4));
}

#[test]
fn a_nested_row_is_as_wide_as_what_its_items_ask_for() {
    let page = Parsed::new(
        "#row, #menu, #tags { display: flex; } #tags { flex-wrap: wrap; } \
         #padded { padding: 0 10px; margin: 0 5px; } #held { flex-shrink: 0; flex-basis: 50px; } \
         #floor { min-width: 60px; } #capped { flex-basis: 20px; }",
        "<div id=row><div id=menu><div id=padded>ab</div><div id=held></div><div id=floor></div>\
         <div id=capped>a b c d</div></div></div>\
         <div style=display:flex;width:1px><div id=tags><div>abcd</div><div>ab</div></div></div>",
    );

    assert_eq!(width_of(&page, "menu"), glyphs(2).saturating_add(au(160)));
    assert_eq!(width_of(&page, "tags"), glyphs(4));
}

#[test]
fn a_row_too_narrow_for_its_items_does_not_overlap_them() {
    for justify in ["space-between", "space-around", "space-evenly"] {
        let page = Parsed::new(
            &format!("#row {{ display: flex; width: 20px; justify-content: {justify}; }}"),
            "<div id=row><a id=a>abcdef</a><a id=b>abcdef</a></div>",
        );

        assert_eq!(page.element("a").content().min_x(), au(0), "{justify}");
        assert_eq!(
            page.element("b").content().min_x(),
            page.element("a").content().max_x(),
            "{justify}"
        );
    }
}

// ---- min / max sizes on flex items and containers --------------------------

/// The border boxes, as `(x, y, width, height)`, of the ids laid out from the
/// parsed `body` in a body with no margin.
fn rects(style: &str, body: &str, ids: &[&str]) -> Vec<(i32, i32, i32, i32)> {
    let markup = format!(
        "<!doctype html><html><head><style>body {{ margin: 0 }} {style}</style></head><body>{body}</body></html>"
    );
    let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
    let dom = snapshot(&tree, tree.document());
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new()
        .resolve(&dom, &sheets)
        .expect("cascade resolves");
    let boxes = BlockLayout::monospace()
        .layout(&styled, &ViewportConstraints::new(au(800), au(600)))
        .expect("layout succeeds");
    let pixels = |value: Au| value.raw().checked_div(au(1).raw()).unwrap();
    ids.iter()
        .map(|id| {
            let rect = box_of(&boxes, &dom, id).border_box();
            (
                pixels(rect.min_x()),
                pixels(rect.min_y()),
                pixels(rect.size().width()),
                pixels(rect.size().height()),
            )
        })
        .collect()
}

const TWO: &str = "<div id=c><div id=a></div><div id=b></div></div>";

#[test]
fn max_width_freezes_a_growing_item_and_the_rest_takes_its_share() {
    let style = "#c{display:flex;width:300px} #c>div{flex-grow:1;height:10px} #a{max-width:50px}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 50, 10), (50, 0, 250, 10)]
    );
}

#[test]
fn min_and_max_violations_are_frozen_by_the_sign_of_their_total() {
    let style = "#c{display:flex;width:300px} #c>div{flex-grow:1;height:10px} \
                 #a{min-width:250px} #b{max-width:100px}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 250, 10), (250, 0, 50, 10)]
    );
}

#[test]
fn max_width_caps_a_basis_larger_than_it_before_shrinking() {
    let style = "#c{display:flex;width:300px} #c>div{width:250px;height:10px} #a{max-width:50px}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 50, 10), (50, 0, 250, 10)]
    );
}

#[test]
fn a_stretched_item_is_clamped_on_the_cross_axis() {
    let style = "#c{display:flex;height:100px} #c>div{width:10px} #a{max-height:30px}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 10, 30), (10, 0, 10, 100)]
    );
}

#[test]
fn a_column_item_is_clamped_on_both_axes() {
    let style = "#c{display:flex;flex-direction:column;width:300px} \
                 #a{max-width:100px;min-height:40px} #b{max-height:5px;height:50px}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 100, 40), (0, 40, 300, 5)]
    );
}

#[test]
fn a_column_with_a_min_height_grows_its_items_to_it() {
    let style = "#c{display:flex;flex-direction:column;min-height:600px} \
                 #a{height:40px} #b{flex-grow:1}";
    assert_eq!(
        rects(style, TWO, &["c", "b"]),
        [(0, 0, 800, 600), (0, 40, 800, 560)]
    );
}

#[test]
fn a_column_with_a_min_height_justifies_inside_it() {
    let style = "#c{display:flex;flex-direction:column;min-height:100px;justify-content:center} \
                 #a{height:20px}";
    assert_eq!(
        rects(style, "<div id=c><div id=a></div></div>", &["a"]),
        [(0, 40, 800, 20)]
    );
}

#[test]
fn a_column_with_a_max_height_shrinks_its_items_into_it() {
    let style = "#c{display:flex;flex-direction:column;max-height:100px} #c>div{height:80px}";
    assert_eq!(
        rects(style, TWO, &["c", "a", "b"]),
        [(0, 0, 800, 100), (0, 0, 800, 50), (0, 50, 800, 50)]
    );
}

#[test]
fn a_row_with_a_min_height_stretches_its_items() {
    let style = "#c{display:flex;min-height:100px} #a{width:10px;height:10px} #b{width:10px}";
    assert_eq!(
        rects(style, TWO, &["c", "b"]),
        [(0, 0, 800, 100), (10, 0, 10, 100)]
    );
}

#[test]
fn an_auto_height_column_counts_the_last_items_trailing_margin() {
    let style = "#c{display:flex;flex-direction:column} #c>div{height:20px;margin-bottom:30px}";
    assert_eq!(rects(style, TWO, &["c"]), [(0, 0, 800, 100)]);
}

#[test]
fn a_reversed_column_keeps_each_margin_on_its_own_side() {
    let style = "#c{display:flex;flex-direction:column-reverse} \
                 #c>div{height:20px} #a{margin-bottom:30px}";
    assert_eq!(
        rects(style, TWO, &["c", "a", "b"]),
        [(0, 0, 800, 70), (0, 20, 800, 20), (0, 0, 800, 20)]
    );
}

// ---- gap -----------------------------------------------------------------

#[test]
fn gap_separates_the_items_of_a_row_before_they_flex() {
    let fixed = "#c{display:flex;gap:80px} #c>div{width:10px;height:10px}";
    assert_eq!(rects(fixed, TWO, &["b"]), [(90, 0, 10, 10)]);
    let flexing = "#c{display:flex;width:300px;column-gap:100px} #c>div{flex-grow:1;height:10px}";
    assert_eq!(
        rects(flexing, TWO, &["a", "b"]),
        [(0, 0, 100, 10), (200, 0, 100, 10)]
    );
}

#[test]
fn gap_separates_the_items_of_a_column_and_counts_in_its_height() {
    let style = "#c{display:flex;flex-direction:column;row-gap:30px} #c>div{height:20px}";
    assert_eq!(
        rects(style, TWO, &["c", "b"]),
        [(0, 0, 800, 70), (0, 50, 800, 20)]
    );
}

#[test]
fn gap_separates_wrapped_lines_and_decides_where_they_break() {
    let style = "#c{display:flex;flex-wrap:wrap;width:100px;gap:5px 20px} \
                 #c>div{width:45px;height:10px}";
    assert_eq!(
        rects(style, TWO, &["c", "b"]),
        [(0, 0, 100, 25), (0, 15, 45, 10)]
    );
}

#[test]
fn a_percentage_column_gap_resolves_against_the_container_width() {
    let style = "#c{display:flex;width:200px;column-gap:25%} #c>div{width:10px;height:10px}";
    assert_eq!(rects(style, TWO, &["b"]), [(60, 0, 10, 10)]);
}

#[test]
fn a_shrink_to_fit_flex_container_includes_its_gaps() {
    let style = "#s{display:inline-block} #c{display:flex;gap:40px} #c>div{width:10px}";
    let body = format!("<span id=s>{TWO}</span>");
    assert_eq!(rects(style, &body, &["s"])[0].2, 60);
}

// ---- auto margins (CSS Flexbox L1 §8.1) ----------------------------------

#[test]
fn an_auto_main_margin_takes_the_free_space_before_justify_content() {
    let style = "#c{display:flex;width:300px;justify-content:center} \
                 #c>div{width:50px;height:10px} #b{margin-left:auto}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 50, 10), (250, 0, 50, 10)]
    );
}

#[test]
fn auto_main_margins_share_the_free_space_equally() {
    let style = "#c{display:flex;width:300px} #c>div{width:50px;height:10px;margin:0 auto}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(50, 0, 50, 10), (200, 0, 50, 10)]
    );
}

#[test]
fn auto_cross_margins_centre_an_item_instead_of_stretching_it() {
    let row = "#c{display:flex;height:100px} #a{width:10px;height:20px;margin:auto 0} \
               #b{width:10px;margin-top:auto}";
    assert_eq!(
        rects(row, TWO, &["a", "b"]),
        [(0, 40, 10, 20), (10, 100, 10, 0)]
    );
    let column = "#c{display:flex;flex-direction:column;width:300px} \
                  #a{width:100px;height:10px;margin:0 auto} #b{margin:0 auto;height:10px}";
    assert_eq!(
        rects(column, TWO, &["a", "b"]),
        [(100, 0, 100, 10), (150, 10, 0, 10)]
    );
}

#[test]
fn an_item_centres_in_a_column_with_a_min_height() {
    let style = "#c{display:flex;flex-direction:column;min-height:100px} \
                 #a{height:20px;margin:auto}";
    let body = "<div id=c><div id=a></div></div>";
    assert_eq!(rects(style, body, &["a"])[0].1, 40);
}

#[test]
fn constraints_bind_where_items_are_measured_and_flexed() {
    let one = "<div id=c><div id=a><div id=b></div></div></div>";
    let column = "#c{display:flex;flex-direction:column;align-items:flex-start} #a{max-width:50px} #b{width:200px;height:10px}";
    assert_eq!(rects(column, one, &["a"]), [(0, 0, 50, 10)]);
    let nested = "#c{display:flex} #a{ display:flex } #b{width:200px;max-width:50px;height:10px}";
    assert_eq!(rects(nested, one, &["a"]), [(0, 0, 50, 10)]);
    let overflowing = "#c{display:flex;width:100px;justify-content:flex-end} \
                       #c>div{width:80px;height:10px;flex-shrink:0} #b{margin-left:auto}";
    assert_eq!(
        rects(overflowing, TWO, &["a", "b"]),
        [(-60, 0, 80, 10), (20, 0, 80, 10)]
    );
}

#[test]
fn a_shrink_target_below_zero_is_corrected_before_the_rest_is_shared() {
    let style =
        "#c{display:flex;width:60px} #c>div{width:100px;min-width:0;height:10px} #b{flex-shrink:4}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 60, 10), (60, 0, 0, 10)]
    );
}

#[test]
fn negative_bounds_and_gaps_are_ignored() {
    let style = "#c{display:flex;column-gap:20px;gap:-10px} #c>div{width:50px;height:10px} \
                 #a{max-width:-5px;max-inline-size:-5px;min-width:-5px}";
    assert_eq!(
        rects(style, TWO, &["a", "b"]),
        [(0, 0, 50, 10), (70, 0, 50, 10)]
    );
}

// ---- the `flex` and `flex-flow` shorthands and `order` (issue #66) ----------

/// A container `#c` holding `#a`, `#b` and `#d`, styled by `source`.
fn three_items(source: &str) -> (DomSnapshot, css::LayoutBoxTree) {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let container = element(&mut tree, root, "c");
    for id in ["a", "b", "d"] {
        element(&mut tree, container, id);
    }
    (snapshot(&tree, root), layout_boxes(&tree, root, source))
}

fn flex_of(source: &str) -> css::domain::computed::flex::FlexStyle {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    element(&mut tree, root, "a");
    let dom = snapshot(&tree, root);
    let sheet = parse_stylesheet(source, Origin::Author);
    let styled = UaCascade::new()
        .resolve(&dom, &sheet)
        .expect("cascade resolves");
    styled.node(find(&dom, "a")).unwrap().style().flex()
}

#[test]
fn two_items_with_flex_one_halve_the_row() {
    let (dom, boxes) = three_items(
        "#c { display: flex; width: 300px; } #a, #b { flex: 1; height: 10px; } #d { display: none; }",
    );
    for (id, left) in [("a", 0), ("b", 150)] {
        let border_box = box_of(&boxes, &dom, id).border_box();
        assert_eq!(border_box.size().width(), au(150), "{id}");
        assert_eq!(border_box.origin().horizontal(), au(left), "{id}");
    }
}

#[test]
fn a_lower_order_is_laid_out_and_painted_first_and_ties_keep_document_order() {
    let (dom, boxes) = three_items(
        "#c { display: flex; width: 300px; } #a, #b, #d { width: 50px; height: 10px; } #b { order: -1; }",
    );
    let lefts =
        ["b", "a", "d"].map(|id| box_of(&boxes, &dom, id).border_box().origin().horizontal());
    assert_eq!(lefts, [au(0), au(50), au(100)]);

    let ids = ["a", "b", "d"].map(|id| find(&dom, id));
    let painted: Vec<SnapshotId> = boxes
        .boxes_in_document_order()
        .map(LayoutBox::node)
        .filter(|node| ids.contains(node))
        .collect();
    assert_eq!(painted, [ids[1], ids[0], ids[2]]);
}

#[test]
fn order_puts_an_element_before_the_text_around_it() {
    let page = Parsed::new(
        "#c { display: flex; width: 300px; } #a { order: -1; }",
        "<div id=\"c\">text<div id=\"a\">a</div></div>",
    );
    assert_eq!(
        box_of(&page.boxes, &page.dom, "a")
            .border_box()
            .origin()
            .horizontal(),
        au(0)
    );
}

#[test]
fn the_flex_shorthand_sets_all_three_longhands() {
    let cases = [
        ("none", "0 0 auto"),
        ("auto", "1 1 auto"),
        ("2", "2 1 0%"),
        ("0", "0 1 0%"),
        ("10px", "1 1 10px"),
        ("2 3", "2 3 0%"),
        ("2 30%", "2 1 30%"),
        ("2 auto", "2 1 auto"),
        ("30px 2", "2 1 30px"),
        ("0 0 200px", "0 0 200px"),
        ("200px 0 0", "0 0 200px"),
        ("0 0 0", "0 0 0px"),
    ];
    for (shorthand, longhands) in cases {
        let [grow, shrink, basis] = longhands.split(' ').collect::<Vec<_>>()[..] else {
            panic!("three longhands")
        };
        assert_eq!(
            flex_of(&format!("#a {{ flex: {shorthand}; }}")),
            flex_of(&format!(
                "#a {{ flex-grow: {grow}; flex-shrink: {shrink}; flex-basis: {basis}; }}"
            )),
            "flex: {shorthand}"
        );
    }
}

#[test]
fn an_invalid_flex_value_drops_the_whole_declaration() {
    let initial = flex_of("#a { color: red; }");
    for value in [
        "content",
        "1 0px 1",
        "0 1 1",
        "1 2 3",
        "-1",
        "1 -5px",
        "1 -5%",
        "10px 20px",
        "none 1",
        "1 1 auto 1",
    ] {
        assert_eq!(
            flex_of(&format!("#a {{ flex: {value}; }}")),
            initial,
            "{value}"
        );
    }
}

#[test]
fn flex_flow_takes_direction_and_wrap_in_either_order() {
    let longhands = flex_of("#a { flex-direction: column; flex-wrap: wrap; }");
    assert_eq!(flex_of("#a { flex-flow: column wrap; }"), longhands);
    assert_eq!(flex_of("#a { flex-flow: wrap column; }"), longhands);
    assert_eq!(
        flex_of("#a { flex-wrap: wrap; flex-flow: column; }"),
        flex_of("#a { flex-direction: column; }")
    );
    assert_eq!(
        flex_of("#a { flex-flow: row column; }"),
        flex_of("#a { color: red; }")
    );
}

#[test]
fn the_new_properties_take_css_wide_keywords_and_variables() {
    let initial = flex_of("#a { color: red; }");
    assert_eq!(
        flex_of(
            "#a { flex: 2; order: 4; flex-flow: column wrap; flex: initial; order: initial; flex-flow: initial; }"
        ),
        initial
    );
    assert_eq!(
        flex_of("#a { --grow: 2; flex: var(--grow); }"),
        flex_of("#a { flex: 2; }")
    );
    assert_eq!(flex_of("#a { order: 1.5; }"), initial);
    assert_eq!(
        flex_of("#a { order: 9999999999; }").order(),
        css::domain::computed::flex::FlexOrder::new(i32::MAX)
    );
}

#[test]
fn a_percentage_basis_of_an_indefinite_column_is_the_content_not_the_height() {
    for declaration in ["flex: 1", "flex-basis: 50%"] {
        let mut tree = dom::DomTree::new();
        let root = tree.document();
        let column = element(&mut tree, root, "c");
        let item = element(&mut tree, column, "a");
        element(&mut tree, item, "inner");
        let dom = snapshot(&tree, root);
        let source = format!(
            "#c {{ display: flex; flex-direction: column; width: 100px; }}
             #a {{ {declaration}; height: 50px; min-height: 0; }} #inner {{ height: 20px; }}"
        );
        let boxes = layout_boxes(&tree, root, &source);
        assert_eq!(
            box_of(&boxes, &dom, "a").border_box().size().height(),
            au(20),
            "{declaration}"
        );
    }
}

/// The content that decides such a basis is laid out without the `height`, so
/// nothing inside it can resolve against that height.
#[test]
fn the_content_of_a_percentage_basis_item_does_not_see_its_declared_height() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let column = element(&mut tree, root, "c");
    let item = element(&mut tree, column, "a");
    element(&mut tree, item, "inner");
    let dom = snapshot(&tree, root);
    let source = "#c { display: flex; flex-direction: column; width: 100px; }
         #a { display: flex; flex-direction: column; flex: 1; height: 100px; min-height: 0; }
         #inner { flex: 0 0 30%; }";

    let boxes = layout_boxes(&tree, root, source);

    assert_eq!(
        box_of(&boxes, &dom, "a").border_box().size().height(),
        au(0)
    );
}
