//! Guards the B1 deliverable of `plano:430-431`: a `<style>` element and a
//! `style=` attribute are **observable** in the `StyledTree` a
//! `CascadeResolver` returns, ordered by specificity. B2 (`plano:435-443`)
//! extends the same chain: `!important`, `rgb()` / `rgba()`, and the parsed
//! `assets/ua.css` base layer.
//!
//! The chain under test is the whole one — `dom::DomTree → snapshot →
//! collect_style_sheets → UaCascade::resolve` — because every link of it is new
//! in B1 and a unit test of any single link would still pass if the next one
//! stopped applying what it was handed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use css::{
    CascadeResolver, ComputedStyle, CssColor, DomSnapshot, Length, LengthEdges, StyleSheetSet,
    StyledTree, UaCascade, collect_style_sheets, snapshot,
};

const RED: CssColor = CssColor::rgb(0xFF, 0x00, 0x00);
const BLUE: CssColor = CssColor::rgb(0x00, 0x00, 0xFF);
const GREEN: CssColor = CssColor::rgb(0x00, 0x80, 0x00);

/// `<html><body><style>{sheet}</style><p class="lead" id="first" {attribute}>Hi</p></body></html>`
fn document(sheet: &str, attribute: Option<&str>) -> (dom::DomTree, dom::NodeId) {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html = child(&mut tree, root, "html");
    let body = child(&mut tree, html, "body");

    let style = child(&mut tree, body, "style");
    text(&mut tree, style, sheet);

    let paragraph = child(&mut tree, body, "p");
    attribute_of(&mut tree, paragraph, "class", "lead");
    attribute_of(&mut tree, paragraph, "id", "first");
    set_inline_style(&mut tree, paragraph, attribute);
    text(&mut tree, paragraph, "Hi");
    (tree, root)
}

fn set_inline_style(tree: &mut dom::DomTree, node: dom::NodeId, attribute: Option<&str>) {
    let Some(value) = attribute else {
        return;
    };
    attribute_of(tree, node, "style", value);
}

fn child(tree: &mut dom::DomTree, parent: dom::NodeId, name: &str) -> dom::NodeId {
    let node = tree
        .create_element(html::TagName::new(name).unwrap())
        .unwrap();
    tree.append_child(parent, node).unwrap();
    node
}

fn attribute_of(tree: &mut dom::DomTree, node: dom::NodeId, name: &str, value: &str) {
    tree.set_attribute(
        node,
        html::AttributeName::new(name).unwrap(),
        html::AttributeValue::new(value),
    )
    .unwrap();
}

fn text(tree: &mut dom::DomTree, parent: dom::NodeId, content: &str) {
    let node = tree.create_text(dom::TextContent::new(content)).unwrap();
    tree.append_child(parent, node).unwrap();
}

/// The whole chain, from a document to the styled tree its own CSS produces.
fn resolve(sheet: &str, attribute: Option<&str>) -> (DomSnapshot, StyledTree) {
    let (tree, root) = document(sheet, attribute);
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new()
        .resolve(&dom, &sheets)
        .expect("the cascade resolves");
    (dom, styled)
}

/// The computed style of the one `<p>`.
fn paragraph_style(sheet: &str, attribute: Option<&str>) -> ComputedStyle {
    let (dom, styled) = resolve(sheet, attribute);
    let id = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
        .expect("the document has a paragraph");
    styled
        .node(id)
        .expect("the paragraph is styled")
        .style()
        .clone()
}

// ---- the deliverable -----------------------------------------------------

#[test]
fn a_style_element_is_applied_through_the_cascade_resolver() {
    let style = paragraph_style("p { color: #0000ff; margin: 4px }", None);

    assert_eq!(style.color(), BLUE, "the author rule set the colour");
    assert_eq!(
        style.margin(),
        LengthEdges::uniform(css::Sizing::Fixed(Length::Pixels(4.0))),
        "the author rule replaced the UA `<p>` margin"
    );
}

#[test]
fn a_style_attribute_outranks_every_rule_that_selects_the_same_node() {
    let style = paragraph_style(
        "p#first.lead { color: #0000ff }",
        Some("color: #ff0000; margin-top: 9px"),
    );

    assert_eq!(
        style.color(),
        RED,
        "an inline declaration beats even an id+class rule (CSS Cascade L4 §6.4.3)"
    );
    assert_eq!(
        style.margin().top(),
        css::Sizing::Fixed(Length::Pixels(9.0)),
        "a longhand from the inline block lands on its own side"
    );
}

#[test]
fn an_id_beats_a_class_which_beats_a_type_whatever_the_source_order() {
    // Source order runs weakest-last on purpose: only specificity can decide.
    let style = paragraph_style(
        "#first { color: #ff0000 } .lead { color: #008000 } p { color: #0000ff }",
        None,
    );
    assert_eq!(style.color(), RED, "`#first` wins");

    let without_id = paragraph_style(".lead { color: #008000 } p { color: #0000ff }", None);
    assert_eq!(without_id.color(), GREEN, "`.lead` wins over `p`");

    let type_only = paragraph_style("p { color: #0000ff }", None);
    assert_eq!(type_only.color(), BLUE);
}

#[test]
fn two_rules_of_equal_specificity_are_decided_by_source_order() {
    let style = paragraph_style(".lead { color: #0000ff } .lead { color: #ff0000 }", None);
    assert_eq!(
        style.color(),
        RED,
        "the later rule wins (CSS Cascade L4 §6.4.4)"
    );
}

#[test]
fn the_author_colour_is_inherited_by_a_descendant_that_no_rule_selects() {
    let (dom, styled) = resolve("body { color: #008000 }", None);
    let paragraph = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
        .expect("a paragraph");

    assert_eq!(
        styled.node(paragraph).expect("styled").style().color(),
        GREEN,
        "`color` inherits, so the body rule reaches the paragraph"
    );
}

#[test]
fn a_media_gated_rule_only_applies_once_the_producer_has_discharged_it() {
    let (tree, root) = document("@media (min-width: 600px) { p { color: #0000ff } }", None);
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);

    let ungated = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
    let paragraph = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
        .expect("a paragraph");
    assert_eq!(
        ungated.node(paragraph).expect("styled").style().color(),
        CssColor::BLACK,
        "a resolver receives no viewport, so it skips an unevaluated condition (PRD-007:56-60)"
    );

    let wide = css::ViewportConstraints::new(whole_px(800), whole_px(600));
    let discharged = UaCascade::new()
        .resolve(&dom, &sheets.matching_viewport(&wide))
        .expect("resolves");
    assert_eq!(
        discharged.node(paragraph).expect("styled").style().color(),
        BLUE,
        "once the producer has evaluated the query, the rule applies"
    );
}

const fn whole_px(pixels: i32) -> graphics::Au {
    graphics::Au::from_whole_px(pixels).expect("a small pixel count fits")
}

// ---- B2: `!important`, `rgb()` / `rgba()`, `assets/ua.css` ---------------

#[test]
fn an_important_declaration_wins_over_a_higher_specificity_normal_one() {
    // `#first.lead` is `(1,1,0)`, strictly stronger than the bare-type `p`
    // rule's `(0,0,1)` — and it still loses, because `!important` is a
    // separate, stronger precedence tier (CSS Cascade L4 §4.2).
    let style = paragraph_style(
        "p { color: #0000ff !important } #first.lead { color: #ff0000 }",
        None,
    );

    assert_eq!(
        style.color(),
        BLUE,
        "the `!important` type-selector rule outranks a normal id+class rule"
    );
}

#[test]
fn important_only_beats_important_by_the_normal_cascade_rules() {
    // Two `!important` declarations still order by specificity, exactly like
    // two normal ones do — `!important` moves a declaration to a stronger
    // tier, it does not disable ordering within that tier.
    let style = paragraph_style(
        "p { color: #0000ff !important } #first.lead { color: #ff0000 !important }",
        None,
    );

    assert_eq!(
        style.color(),
        RED,
        "both declarations are `!important`, so specificity decides again"
    );
}

#[test]
fn rgb_and_rgba_colours_apply_through_the_cascade_resolver() {
    let style = paragraph_style(
        "p { color: rgb(0, 0, 255); background-color: rgba(255, 0, 0, 0.5) }",
        None,
    );

    assert_eq!(style.color(), BLUE, "`rgb()` parses and applies");
    assert_eq!(
        style.background_color(),
        CssColor::rgba(0xFF, 0x00, 0x00, 0x80),
        "`rgba()`'s float alpha resolves to the nearest 8-bit level"
    );
}

#[test]
fn rgb_clamps_an_out_of_range_component_instead_of_refusing_it() {
    let style = paragraph_style("p { color: rgb(300, -10, 128) }", None);

    assert_eq!(
        style.color(),
        CssColor::rgb(0xFF, 0x00, 0x80),
        "300 clamps to 255 and -10 clamps to 0 (CSS Color L4 §5.1), never a refusal"
    );
}

#[test]
fn the_initial_keyword_resets_a_property_ignoring_inheritance() {
    let style = paragraph_style("body { color: #008000 } p { color: initial }", None);

    assert_eq!(
        style.color(),
        CssColor::BLACK,
        "`initial` takes the CSS initial value, not the inherited body colour"
    );
}

#[test]
fn the_inherit_keyword_forces_inheritance_of_a_non_inherited_property() {
    let style = paragraph_style(
        "body { background-color: #008000 } p { background-color: inherit }",
        None,
    );

    assert_eq!(
        style.background_color(),
        GREEN,
        "`background-color` does not normally inherit, but `inherit` forces it"
    );
}

#[test]
fn the_ua_sheet_still_gives_a_heading_and_a_paragraph_their_classic_shape() {
    // Proves `assets/ua.css`, parsed by `UaCascade::new`, reproduces exactly
    // what B1's hard-coded `style_for_tag` used to set — with no author CSS
    // at all.
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html = child(&mut tree, root, "html");
    let body = child(&mut tree, html, "body");
    let heading = child(&mut tree, body, "h1");
    text(&mut tree, heading, "Alloy");
    let paragraph = child(&mut tree, body, "p");
    text(&mut tree, paragraph, "Hi");

    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");

    let heading_style = styled.node(styled_id(&dom, "h1")).expect("styled").style();
    assert_eq!(heading_style.display(), css::Display::Block);
    // `2em` of the root's initial 16px, stored computed (CSS Fonts 4 §2.5).
    assert_eq!(heading_style.font_size(), Length::Pixels(32.0));
    assert_eq!(
        heading_style.margin(),
        margins_above_and_below(Length::Em(0.67))
    );

    let paragraph_style = styled.node(styled_id(&dom, "p")).expect("styled").style();
    assert_eq!(
        paragraph_style.margin(),
        margins_above_and_below(Length::Pixels(16.0)),
        "the UA `<p>` margin still comes through, now from assets/ua.css"
    );
}

#[test]
fn the_ua_sheet_gives_a_link_the_standard_link_blue_colour() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html = child(&mut tree, root, "html");
    let body = child(&mut tree, html, "body");
    let anchor = child(&mut tree, body, "a");
    // `a[href]` stands for `:link` (#133); an `<a>` without `href` is not a link.
    attribute_of(&mut tree, anchor, "href", "/next");
    text(&mut tree, anchor, "Link");

    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");

    let anchor_style = styled.node(styled_id(&dom, "a")).expect("styled").style();
    assert_eq!(anchor_style.display(), css::Display::Inline);
    assert_eq!(
        anchor_style.color(),
        css::CssColor::rgb(0x00, 0x00, 0xEE),
        "standard UA default link color is #0000ee"
    );
}

/// `assets/ua.css` declares `input, button, select, textarea { display:
/// inline-block }` and `li { display: list-item }`; an unparsed keyword used to
/// drop both rules, leaving every control on its own line (issues #2/#3).
#[test]
fn the_ua_sheet_gives_form_controls_inline_block_and_list_items_list_item() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html = child(&mut tree, root, "html");
    let body = child(&mut tree, html, "body");
    let input = child(&mut tree, body, "input");
    attribute_of(&mut tree, input, "type", "submit");
    let button = child(&mut tree, body, "button");
    text(&mut tree, button, "Go");
    let list = child(&mut tree, body, "ul");
    let item = child(&mut tree, list, "li");
    text(&mut tree, item, "one");

    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
    let display_of = |tag: &str| {
        let style = styled.node(styled_id(&dom, tag)).expect("styled").style();
        style.display()
    };

    assert_eq!(display_of("input"), css::Display::InlineBlock);
    assert_eq!(display_of("button"), css::Display::InlineBlock);
    assert_eq!(display_of("li"), css::Display::ListItem);
    assert_eq!(display_of("ul"), css::Display::Block);
}

fn styled_id(dom: &DomSnapshot, tag: &str) -> css::SnapshotId {
    let tag_name = html::TagName::new(tag).expect("a valid tag name");
    dom.nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&tag_name))
        .expect("the document has the requested tag")
}

// ---- collection itself ---------------------------------------------------

#[test]
fn collection_finds_the_style_element_and_the_style_attribute_separately() {
    let (tree, root) = document("p { color: #0000ff }", Some("margin: 2px"));
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);

    assert_eq!(sheets.len(), 1, "one author rule");
    assert_eq!(sheets.inline().len(), 1, "one inline block");
    assert!(sheets.notes().is_empty(), "nothing needed recovering");
}

#[test]
fn a_document_with_no_css_collects_an_empty_set() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html = child(&mut tree, root, "html");
    child(&mut tree, html, "body");

    let sheets = collect_style_sheets(&snapshot(&tree, root));
    assert_eq!(sheets, StyleSheetSet::new());
}

#[test]
fn an_empty_style_attribute_records_no_inline_block() {
    let (tree, root) = document("", Some(""));
    let sheets = collect_style_sheets(&snapshot(&tree, root));
    assert!(sheets.inline().is_empty());
}

#[test]
fn the_style_element_itself_is_never_painted() {
    let (dom, styled) = resolve("style { color: #ff0000 }", None);
    let element = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::Style))
        .expect("the style element");

    assert!(
        styled
            .node(element)
            .expect("styled")
            .style()
            .display()
            .is_none(),
        "the UA `display: none` for `<style>` is the base an author rule that \
         sets only `color` does not overwrite"
    );
}

#[test]
fn a_recovered_rule_leaves_a_note_without_costing_the_rules_around_it() {
    let (tree, root) = document(
        "p { color: #0000ff } :has(x) { color: #ff0000 } p { margin: 3px }",
        None,
    );
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);

    assert_eq!(sheets.len(), 2, "both `p` rules survive");
    assert_eq!(sheets.notes().len(), 1, "the `:has()` rule left one note");

    let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
    let paragraph = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
        .expect("a paragraph");
    let style = styled.node(paragraph).expect("styled").style();

    assert_eq!(style.color(), BLUE);
    assert_eq!(
        style.margin(),
        LengthEdges::uniform(css::Sizing::Fixed(Length::Pixels(3.0)))
    );
}

#[test]
fn a_comma_group_applies_the_members_inside_the_cut_and_notes_the_rest() {
    // Old behaviour dropped this whole rule because `.lead::before` is outside
    // the cut; now the `p` member still styles the paragraph, and the dropped
    // member leaves exactly one note.
    let (tree, root) = document("p, .lead::before, #missing::after { color: #0000ff }", None);
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);

    assert_eq!(sheets.len(), 1, "the rule survives on its readable member");
    assert_eq!(sheets.notes().len(), 2, "one note per dropped comma member");

    let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
    let paragraph = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
        .expect("a paragraph");
    assert_eq!(
        styled.node(paragraph).expect("styled").style().color(),
        BLUE,
        "the `p` member of the comma group still applied"
    );
}

#[test]
fn a_comma_inside_an_unsupported_functional_pseudo_class_is_not_a_group_separator() {
    // `:not(` / `:is(` / `:where(` tokenize as a function, not a bare `(`; the
    // `,` between their arguments must not be read as the start of the next
    // comma member, or the `)` lands where `{` belongs and the `p` member is
    // lost with the rest of the rule.
    for selector in [".x:not(.a, .b)", ":is(h1, h2) span", ":where(.a, .b)"] {
        let (tree, root) = document(&format!("p, {selector} {{ color: #0000ff }}"), None);
        let dom = snapshot(&tree, root);
        let sheets = collect_style_sheets(&dom);

        assert_eq!(sheets.len(), 1, "`p, {selector}` keeps its rule");
        assert_eq!(
            sheets.notes().len(),
            1,
            "`{selector}` is dropped as one member, with one note"
        );

        let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
        let paragraph = dom
            .nodes_in_document_order()
            .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
            .expect("a paragraph");
        assert_eq!(
            styled.node(paragraph).expect("styled").style().color(),
            BLUE,
            "the `p` member next to `{selector}` still applied"
        );
    }
}

#[test]
fn a_comma_group_with_no_readable_member_still_drops_its_rule_whole() {
    let (tree, root) = document(
        "::before, ::after { color: #ff0000 } p { color: #0000ff }",
        None,
    );
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);

    assert_eq!(sheets.len(), 1, "only the trailing `p` rule is kept");
    assert!(
        !sheets.notes().is_empty(),
        "the unreadable group left a note"
    );

    let styled = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
    let paragraph = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(css::NodeRef::tag) == Some(&html::TagName::P))
        .expect("a paragraph");
    assert_eq!(
        styled.node(paragraph).expect("styled").style().color(),
        BLUE,
        "recovery continued to the next rule after the whole-group failure"
    );
}

#[test]
fn a_bad_member_mid_group_is_resynced_past_without_swallowing_the_next_one() {
    // The refused member carries a combinator and a functional pseudo-class;
    // the boundary scan has to skip all of it and land on the `,` so `.lead`
    // is still read.
    let style = paragraph_style("div:has(x) > a, .lead { color: #0000ff }", None);
    assert_eq!(
        style.color(),
        BLUE,
        "`.lead` after a multi-token refused member still parsed"
    );
}

// ---- fonts increment: `font-family` -------------------------------------

#[test]
fn a_font_family_list_keeps_its_order_and_folds_bare_multi_word_names() {
    let style = paragraph_style(
        "p { font-family: \"Helvetica Neue\", PT Sans, monospace }",
        None,
    );
    assert_eq!(
        style.font_family().to_string(),
        "Helvetica Neue, PT Sans, monospace",
        "quoted names, space-folded bare names and a trailing generic all survive in order"
    );
}

#[test]
fn font_family_inherits_to_a_descendant_no_rule_selects() {
    let style = paragraph_style("body { font-family: monospace }", None);
    assert_eq!(
        style.font_family().to_string(),
        "monospace",
        "`font-family` is inherited (CSS Fonts L4), so the body rule reaches the paragraph"
    );
}

#[test]
fn the_initial_font_family_is_the_empty_list() {
    let style = paragraph_style("p { color: #000 }", None);
    assert!(
        style.font_family().is_empty(),
        "with no author `font-family`, the computed list defers to the provider default"
    );
}

#[test]
fn the_initial_keyword_clears_an_inherited_font_family() {
    let style = paragraph_style(
        "body { font-family: monospace } p { font-family: initial }",
        None,
    );
    assert!(
        style.font_family().is_empty(),
        "`initial` resets to the empty list even though the parent set one"
    );
}

#[test]
fn a_list_keeps_every_family_of_a_real_chain() {
    let style = paragraph_style(
        "p { font-family: Georgia, \"Times New Roman\", Times, serif }",
        None,
    );
    assert_eq!(
        style.font_family().to_string(),
        "Georgia, Times New Roman, Times, serif"
    );
}

#[test]
fn a_chain_past_the_capacity_keeps_its_generic_as_the_last_family() {
    let names: Vec<String> = (1..40).map(|index| format!("f{index}")).collect();
    let sheet = format!("p {{ font-family: {}, monospace }}", names.join(", "));
    let style = paragraph_style(&sheet, None);
    let kept: Vec<String> = style
        .font_family()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(kept.len(), 32);
    assert_eq!(kept.first().map(String::as_str), Some("f1"));
    assert_eq!(kept.get(30).map(String::as_str), Some("f31"));
    assert_eq!(kept.last().map(String::as_str), Some("monospace"));
}

#[test]
fn a_family_name_is_kept_whole_up_to_256_bytes_and_skipped_past_them() {
    let long = "a".repeat(256);
    let too_long = "b".repeat(257);
    let sheet = format!("p {{ font-family: \"{too_long}\", \"{long}\", serif }}");
    let style = paragraph_style(&sheet, None);
    assert_eq!(style.font_family().to_string(), format!("{long}, serif"));
}

#[test]
fn the_cascade_is_deterministic_across_repeated_resolutions() {
    let (tree, root) = document(
        "#first { color: #ff0000 } .lead { color: #008000 } p { color: #0000ff }",
        Some("margin: 1px"),
    );
    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);
    let first = UaCascade::new().resolve(&dom, &sheets).expect("resolves");

    for _run in 0..100 {
        let again = UaCascade::new().resolve(&dom, &sheets).expect("resolves");
        assert_eq!(again, first, "the sort key is total (PRD-007:100)");
    }
}

#[test]
fn style_element_media_attribute_is_attached_to_rules() {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html_node = child(&mut tree, root, "html");
    let body = child(&mut tree, html_node, "body");

    let style_print = child(&mut tree, body, "style");
    attribute_of(&mut tree, style_print, "media", "print");
    text(&mut tree, style_print, "body { color: #ff0000; }");

    let style_screen = child(&mut tree, body, "style");
    attribute_of(&mut tree, style_screen, "media", "(min-width: 300px)");
    text(&mut tree, style_screen, "p { color: #0000ff; }");

    let dom = snapshot(&tree, root);
    let sheets = collect_style_sheets(&dom);

    let constraints_400 = css::ViewportConstraints::new(whole_px(400), whole_px(200));
    let constraints_200 = css::ViewportConstraints::new(whole_px(200), whole_px(200));

    let matching_400 = sheets.matching_viewport(&constraints_400);
    let matching_200 = sheets.matching_viewport(&constraints_200);

    assert_eq!(matching_400.len(), 1);
    assert_eq!(matching_200.len(), 0);
}

/// `length` above and below, and no margin at either side.
const fn margins_above_and_below(length: Length) -> css::MarginEdges {
    let side = css::Sizing::Fixed(length);
    let none = css::Sizing::Fixed(Length::ZERO);
    LengthEdges::new(side, none, side, none)
}
