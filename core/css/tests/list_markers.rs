//! List markers (CSS Lists L3 §3, issue #71): which node each list item gets,
//! what it reads, and what `list-style` computes to.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use css::{
    CascadeResolver, ListStylePosition, ListStyleType, MarkerKind, MarkerShape, StyledNode,
    StyledTree, UaCascade, collect_style_sheets, snapshot,
};

fn styled(body: &str) -> StyledTree {
    let markup = format!("<!doctype html><html><body>{body}</body></html>");
    let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
    let dom = snapshot(&tree, tree.document());
    let sheets = collect_style_sheets(&dom);
    UaCascade::new()
        .resolve(&dom, &sheets)
        .expect("the cascade resolves")
}

fn markers(tree: &StyledTree) -> impl Iterator<Item = &StyledNode> {
    let mut markers: Vec<&StyledNode> = tree
        .nodes_in_document_order()
        .filter(|node| node.marker().is_some())
        .collect();
    markers.sort_by_key(|marker| marker.parent().map(css::SnapshotId::index));
    markers.into_iter()
}

/// What each marker reads, in the order of its items.
fn texts(body: &str) -> Vec<String> {
    markers(&styled(body))
        .filter_map(|marker| marker.text().map(|text| text.as_str().to_owned()))
        .collect()
}

fn shapes(body: &str) -> Vec<MarkerShape> {
    markers(&styled(body))
        .filter_map(|marker| match marker.marker()? {
            MarkerKind::Shape(shape) => Some(shape),
            _ => None,
        })
        .collect()
}

#[test]
fn an_ordered_list_counts_from_one() {
    assert_eq!(texts("<ol><li>a<li>b<li>c</ol>"), ["1. ", "2. ", "3. "]);
}

#[test]
fn a_marker_is_the_first_child_of_its_item() {
    let tree = styled("<ol><li>a</li></ol>");
    let marker = markers(&tree).next().expect("a marker");
    let item = tree
        .node(marker.parent().expect("an item"))
        .expect("styled");
    assert_eq!(item.children().iter().next(), Some(marker.node()));
    assert!(marker.is_generated());
}

#[test]
fn list_style_none_shows_no_marker() {
    assert!(texts("<ol style='list-style: none'><li>a</ol>").is_empty());
    assert!(shapes("<ul style='list-style-type: none'><li>a</ul>").is_empty());
}

#[test]
fn start_value_and_reversed_set_the_numbers() {
    assert_eq!(
        texts("<ol start=5><li>a<li value=10>b<li>c</ol>"),
        ["5. ", "10. ", "11. "]
    );
    assert_eq!(
        texts("<ol reversed><li>a<li>b<li>c</ol>"),
        ["3. ", "2. ", "1. "]
    );
    assert_eq!(
        texts("<ol reversed start=0><li>a<li>b</ol>"),
        ["0. ", "-1. "]
    );
}

#[test]
fn numbers_stop_at_the_ends_of_the_range() {
    assert_eq!(
        texts("<ol start=2147483647><li>a<li>b</ol>"),
        ["2147483647. ", "2147483647. "]
    );
    assert_eq!(
        texts("<ol reversed start=-999999999999><li>a<li>b</ol>"),
        ["-2147483648. ", "-2147483648. "]
    );
}

#[test]
fn a_wrapper_does_not_restart_the_count_and_a_nested_list_has_its_own() {
    assert_eq!(
        texts("<ol><li>a<ol><li>b</ol><div><li>c</div></ol>"),
        ["1. ", "1. ", "2. "]
    );
}

#[test]
fn items_that_make_no_box_are_not_counted() {
    assert_eq!(
        texts("<ol><li>a<li hidden>b<section hidden><li>x</section><li>d</ol>"),
        ["1. ", "2. "]
    );
}

#[test]
fn any_list_item_display_gets_a_marker() {
    let body = "<div style='display:list-item; list-style-type:upper-roman'>a</div>";
    assert_eq!(texts(body), ["I. "]);
}

#[test]
fn the_type_attribute_is_a_hint_authors_override() {
    assert_eq!(texts("<ol type=a><li>a<li type=I>b</ol>"), ["a. ", "II. "]);
    let body = "<style>ol { list-style-type: lower-greek }</style><ol type=A><li>a</ol>";
    assert_eq!(texts(body), ["α. "]);
}

#[test]
fn nested_unordered_lists_change_their_bullet() {
    let body = "<ul><li>a<ul><li>b<ul><li>c<ul><li>d</ul></ul></ul></ul>";
    let square = MarkerShape::Square;
    assert_eq!(
        shapes(body),
        [MarkerShape::Disc, MarkerShape::Circle, square, square]
    );
}

#[test]
fn a_string_is_shown_as_written_and_an_unknown_style_counts() {
    assert_eq!(
        texts("<ul style=\"list-style-type: '- '\"><li>a</ul>"),
        ["- "]
    );
    assert_eq!(
        texts("<ul style='list-style-type: hebrew'><li>a</ul>"),
        ["1. "]
    );
}

#[test]
fn the_shorthand_reads_its_parts_in_any_order() {
    let parse = |value: &str| {
        let tree = styled(&format!("<ul style='list-style: {value}'><li>a</ul>"));
        let item = markers(&tree)
            .next()
            .map(|marker| marker.style().list_style().clone());
        item.map(|list| (list.kind().clone(), list.position()))
    };
    let inside = ListStylePosition::Inside;
    let outside = ListStylePosition::Outside;
    assert_eq!(
        parse("inside square"),
        Some((ListStyleType::Square, inside))
    );
    assert_eq!(parse("square none"), Some((ListStyleType::Square, outside)));
    assert_eq!(parse("inside"), Some((ListStyleType::Disc, inside)));
    assert_eq!(parse("none"), None);
    assert_eq!(parse("none none inside"), None);
    // Refused whole, so the list keeps its disc.
    assert_eq!(
        parse("url(a.png) inside"),
        Some((ListStyleType::Disc, outside))
    );
    assert_eq!(parse("square circle"), Some((ListStyleType::Disc, outside)));
    assert_eq!(parse("unset"), Some((ListStyleType::Disc, outside)));
}

#[test]
fn var_and_inherit_reach_the_marker() {
    let body = "<style>ul { --k: square } li { list-style-type: var(--k) }</style><ul><li>a</ul>";
    assert_eq!(shapes(body), [MarkerShape::Square]);
    let body = "<ol style='list-style: circle'><li style='list-style: inherit'>a</ol>";
    assert_eq!(shapes(body), [MarkerShape::Circle]);
}

#[test]
fn a_summary_has_a_triangle_that_follows_the_open_attribute() {
    assert_eq!(
        shapes("<details><summary>S</summary></details><details open></details>"),
        [MarkerShape::DisclosureClosed, MarkerShape::DisclosureOpen]
    );
}
