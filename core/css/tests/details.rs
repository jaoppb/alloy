//! `<details>` (WHATWG HTML §15.5.5, issue #92): a closed one renders its first
//! `<summary>` only, and one without a `<summary>` reads "Details".

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use css::{
    BlockLayout, CascadeResolver, Display, DomSnapshot, LayoutEngine, SnapshotId, StyledNode,
    StyledTree, UaCascade, ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::Au;

struct Styled {
    dom: DomSnapshot,
    tree: StyledTree,
}

impl Styled {
    fn new(body: &str) -> Self {
        let markup = format!("<!doctype html><html><body>{body}</body></html>");
        let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
        let dom = snapshot(&tree, tree.document());
        let sheets = collect_style_sheets(&dom);
        let tree = UaCascade::new()
            .resolve(&dom, &sheets)
            .expect("the cascade resolves");
        Self { dom, tree }
    }

    /// Every text layout places on the page, in document order of the boxes.
    fn painted(&self) -> Vec<&str> {
        let viewport = ViewportConstraints::new(
            Au::from_whole_px(800).unwrap(),
            Au::from_whole_px(600).unwrap(),
        );
        let boxes = BlockLayout::monospace()
            .layout(&self.tree, &viewport)
            .expect("layout succeeds");
        let mut texts: Vec<(Au, Au, &str)> = boxes
            .boxes_in_document_order()
            // Text is painted from line boxes only, never their block box.
            .filter(|laid| laid.text().is_some())
            .filter_map(|laid| {
                let text = self.tree.node(laid.node())?.text()?.as_str();
                Some((laid.content().min_y(), laid.content().min_x(), text))
            })
            .collect();
        texts.sort_by_key(|&(y, x, _)| (y, x));
        texts.into_iter().map(|(_, _, text)| text).collect()
    }

    fn id_of(&self, tag: &str) -> SnapshotId {
        self.dom
            .nodes_in_document_order()
            .find(|&id| self.dom.node(id).and_then(css::NodeRef::tag_str) == Some(tag))
            .unwrap_or_else(|| panic!("the fixture has a <{tag}>"))
    }

    fn element(&self, tag: &str) -> &StyledNode {
        self.tree.node(self.id_of(tag)).expect("styled")
    }
}

#[test]
fn a_closed_details_renders_its_summary_only() {
    let styled = Styled::new("<details>loose<p>hidden</p><summary>S</summary></details>");
    assert_eq!(styled.painted(), ["S"]);
}

#[test]
fn an_open_details_renders_everything() {
    let styled = Styled::new("<details open><summary>S</summary><p>shown</p>loose</details>");
    assert_eq!(styled.painted(), ["S", "shown", "loose"]);
}

#[test]
fn only_the_first_summary_survives_closing() {
    let styled = Styled::new("<details><summary>one</summary><summary>two</summary></details>");
    assert_eq!(styled.painted(), ["one"]);
}

#[test]
fn the_first_summary_comes_first_wherever_it_is_written() {
    let body = "<p>before</p><summary>S</summary><summary>second</summary>";
    let open = Styled::new(&format!("<details open>{body}</details>"));
    assert_eq!(open.painted(), ["S", "before", "second"]);
    let closed = Styled::new(&format!("<details>{body}</details>"));
    assert_eq!(closed.painted(), ["S"]);

    let details = open.element("details");
    let children: Vec<SnapshotId> = details.children().iter().collect();
    let written: Vec<SnapshotId> = open
        .dom
        .node(details.node())
        .expect("a document node")
        .children()
        .collect();
    assert_eq!(children, [written[1], written[0], written[2]]);
}

#[test]
fn author_css_cannot_reveal_closed_content() {
    let styled = Styled::new(
        "<style>details p { display: block } details * { display: inline }</style>\
         <details><summary>S</summary><p>hidden</p></details>",
    );
    assert_eq!(styled.painted(), ["S"]);
}

#[test]
fn a_details_without_a_summary_reads_details_closed_or_open() {
    let closed = Styled::new("<details><p>hidden</p></details>");
    assert_eq!(closed.painted(), ["Details"]);
    let open = Styled::new("<details open><p>shown</p></details>");
    assert_eq!(open.painted(), ["Details", "shown"]);
    let empty = Styled::new("<details></details>");
    assert_eq!(empty.painted(), ["Details"]);
}

#[test]
fn the_built_in_summary_inherits_and_ignores_summary_rules() {
    let styled = Styled::new(
        "<style>details { color: #ff0000 } summary { display: none }</style><details></details>",
    );
    assert_eq!(styled.painted(), ["Details"]);
    let details = styled.element("details");
    let label_id = details
        .children()
        .iter()
        .next()
        .expect("a built-in summary");
    let label = styled.tree.node(label_id).expect("styled");
    assert_eq!(label.parent(), Some(details.node()));
    assert_eq!(label.style().color(), details.style().color());
    assert_eq!(label.style().display(), Display::ListItem);
    assert!(styled.dom.node(label_id).is_none(), "no DOM counterpart");
}

#[test]
fn nested_and_sibling_details_each_get_their_own_label() {
    let styled =
        Styled::new("<details open><details><p>hidden</p></details></details><details></details>");
    assert_eq!(styled.painted(), ["Details", "Details", "Details"]);
}

#[test]
fn a_hidden_details_shows_no_label() {
    let styled = Styled::new("<details hidden></details>");
    assert!(styled.painted().is_empty());
}

#[test]
fn only_a_summary_inside_details_is_a_list_item() {
    let inside = Styled::new("<details><summary>S</summary></details>");
    assert_eq!(
        inside.element("summary").style().display(),
        Display::ListItem
    );
    let stray = Styled::new("<summary>S</summary>");
    assert_eq!(stray.element("summary").style().display(), Display::Block);
}
