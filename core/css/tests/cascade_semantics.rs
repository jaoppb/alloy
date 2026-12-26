//! Cascade semantics that only show up across a whole resolution — the chain
//! `dom::DomTree → snapshot → collect_style_sheets → UaCascade::resolve`:
//!
//! - custom properties and `var()` (CSS Variables L1): inheritance, fallback,
//!   case-sensitivity, `style=` precedence, invalid at computed-value time →
//!   `unset`, cycles, and the substitution expansion cap;
//! - logical properties (CSS Logical L1 §4): the element's **final**
//!   `writing-mode` / `direction` decide the mapping whatever the declaration
//!   order, `initial` / `inherit` reach every logical property, and the
//!   flow-relative box values are not inherited;
//! - text values relative to the right thing: `bolder` / `lighter` against the
//!   parent's weight (CSS Fonts 4 §2.2), and `em` / `%` line heights and
//!   spacings inherited as absolute lengths (CSS 2.1 §10.8.1, CSS Text L3 §8).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use css::domain::computed::logical::Direction;
use css::domain::computed::text_advance::FontWeight;
use css::domain::computed::variables::{
    CustomPropertiesMap, VariableError, VariableName, VariableValue,
};
use css::domain::computed::visual::{BorderColor, BorderStyle};
use css::infrastructure::cascade::variable_values::{
    MAX_SUBSTITUTED_BYTES, MAX_VAR_VALUE_BYTES, parse_custom_properties_block, resolve_variable,
    substitute_variables,
};
use css::{
    CascadeResolver, ComputedStyle, CssColor, DomSnapshot, ElementFontSize, FontContext, Length,
    RootFontSize, Sizing, StyledTree, UaCascade, collect_style_sheets, snapshot,
};
use graphics::Au;

const RED: CssColor = CssColor::rgb(0xFF, 0x00, 0x00);
const BLUE: CssColor = CssColor::rgb(0x00, 0x00, 0xFF);
const GREEN: CssColor = CssColor::rgb(0x00, 0x80, 0x00);

/// How long the hostile doubling chain may take to be rejected — generous for
/// a debug build on a loaded CI runner, yet orders of magnitude below what
/// expanding `2^30` copies would cost.
const HOSTILE_CHAIN_BUDGET: Duration = Duration::from_secs(1);

/// How deep the hostile doubling chain goes: thirty levels is `2^30` copies
/// of the leaf without the expansion cap.
const HOSTILE_CHAIN_DEPTH: usize = 30;

/// Far more links than any native stack could recurse through.
const LONG_CHAIN_LINKS: usize = 100_000;
/// Both font sizes at `pixels`.
const fn sized(pixels: i32) -> FontContext {
    FontContext::new(
        ElementFontSize::new(au(pixels)),
        RootFontSize::new(au(pixels)),
    )
}

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

/// The `style=` attributes of the two nested elements a test may decorate.
#[derive(Clone, Copy, Default)]
struct InlineStyles<'text> {
    outer: Option<&'text str>,
    inner: Option<&'text str>,
}

/// The resolved document:
///
/// ```html
/// <html><body>
///   <style>{sheet}</style>
///   <h1>Title</h1>
///   <div id="outer" style="{outer}"><p id="inner" style="{inner}"><span>Hi</span></p></div>
/// </body></html>
/// ```
struct Resolved {
    dom: DomSnapshot,
    styled: StyledTree,
}

impl Resolved {
    fn new(sheet: &str, inline: InlineStyles<'_>) -> Self {
        let (tree, root) = document(sheet, inline);
        let dom = snapshot(&tree, root);
        let sheets = collect_style_sheets(&dom);
        let styled = UaCascade::new()
            .resolve(&dom, &sheets)
            .expect("the cascade resolves");
        Self { dom, styled }
    }

    /// The computed style of the first element named `tag`.
    fn style(&self, tag: &str) -> ComputedStyle {
        let tag_name = html::TagName::new(tag).expect("a valid tag name");
        let id = self
            .dom
            .nodes_in_document_order()
            .find(|id| self.dom.node(*id).and_then(css::NodeRef::tag) == Some(&tag_name))
            .expect("the document has the requested tag");
        self.styled
            .node(id)
            .expect("the node is styled")
            .style()
            .clone()
    }
}

fn style_of(sheet: &str, tag: &str) -> ComputedStyle {
    Resolved::new(sheet, InlineStyles::default()).style(tag)
}

fn document(sheet: &str, inline: InlineStyles<'_>) -> (dom::DomTree, dom::NodeId) {
    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let html = child(&mut tree, root, "html");
    let body = child(&mut tree, html, "body");
    let style = child(&mut tree, body, "style");
    text(&mut tree, style, sheet);
    let heading = child(&mut tree, body, "h1");
    text(&mut tree, heading, "Title");
    let outer = child(&mut tree, body, "div");
    decorate(&mut tree, outer, "outer", inline.outer);
    let inner = child(&mut tree, outer, "p");
    decorate(&mut tree, inner, "inner", inline.inner);
    let leaf = child(&mut tree, inner, "span");
    text(&mut tree, leaf, "Hi");
    (tree, root)
}

fn decorate(tree: &mut dom::DomTree, node: dom::NodeId, id: &str, inline: Option<&str>) {
    attribute_of(tree, node, "id", id);
    let Some(declarations) = inline else {
        return;
    };
    attribute_of(tree, node, "style", declarations);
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

/// `--v0: x; --v1: var(--v0) var(--v0); …; --v{depth}: …` — every level twice
/// the length of the one below it.
fn doubling_chain(depth: usize) -> String {
    let mut declarations = String::from("--v0: x;");
    for (below, level) in (1..=depth).enumerate() {
        write!(
            declarations,
            " --v{level}: var(--v{below}) var(--v{below});"
        )
        .unwrap();
    }
    declarations
}

// ---- custom properties and var() (CSS Variables L1) ------------------------

#[test]
fn a_custom_property_on_the_root_reaches_a_descendant_through_var() {
    assert_eq!(
        style_of("html { --c: red } p { color: var(--c) }", "p").color(),
        RED
    );
}

#[test]
fn a_custom_property_is_inherited_from_an_ancestor_no_rule_selects_twice() {
    let span = style_of("div { --c: blue } span { color: var(--c) }", "span");
    assert_eq!(span.color(), BLUE);
}

#[test]
fn an_undefined_variable_falls_back_to_the_var_fallback() {
    assert_eq!(
        style_of("p { color: var(--missing, blue) }", "p").color(),
        BLUE
    );
}

#[test]
fn custom_property_names_are_case_sensitive() {
    let sheet = "div { --C: red; --c: blue } p { color: var(--c) } span { color: var(--C) }";
    let resolved = Resolved::new(sheet, InlineStyles::default());
    assert_eq!(resolved.style("p").color(), BLUE);
    assert_eq!(resolved.style("span").color(), RED);
}

#[test]
fn an_inline_custom_property_overrides_the_sheet() {
    let inline = InlineStyles {
        inner: Some("--c: green"),
        ..InlineStyles::default()
    };
    let resolved = Resolved::new("p { --c: red; color: var(--c) }", inline);
    assert_eq!(resolved.style("p").color(), GREEN);
}

#[test]
fn an_unresolvable_var_on_an_inherited_property_computes_to_the_parent_value() {
    // `p { color: red }` loses to the higher-specificity `#inner` rule even
    // though that rule's value is invalid at computed-value time: the
    // property becomes `unset`, i.e. inherits the `div`'s blue.
    let sheet = "div { color: blue } p { color: red } #inner { color: var(--missing) }";
    assert_eq!(style_of(sheet, "p").color(), BLUE);
}

#[test]
fn an_unresolvable_var_on_a_non_inherited_property_computes_to_initial() {
    let sheet = "p { width: 50px } #inner { width: var(--missing) }";
    assert_eq!(style_of(sheet, "p").width(), Sizing::Auto);
}

#[test]
fn a_substituted_value_that_does_not_parse_is_invalid_at_computed_value_time() {
    let sheet = "p { --word: banana; width: 50px } #inner { width: var(--word) }";
    assert_eq!(style_of(sheet, "p").width(), Sizing::Auto);
}

#[test]
fn a_reference_cycle_makes_the_property_unset() {
    let sheet = "div { color: blue } \
                 p { --a: var(--b); --b: var(--a); width: 50px; color: red } \
                 #inner { width: var(--a); color: var(--b) }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(paragraph.width(), Sizing::Auto);
    assert_eq!(paragraph.color(), BLUE);
}

/// CSS Variables L1 §2.3: every custom property in a cycle is invalid, a
/// reference inside a fallback counting as an edge — so the answer cannot
/// depend on which name sorts first.
#[test]
fn a_cycle_through_a_fallback_invalidates_every_member_whatever_the_names() {
    let first = style_of(
        "p { --a: var(--b); --b: var(--a, 5px); width: var(--a, 1px) }",
        "p",
    );
    let mirrored = style_of(
        "p { --z: var(--y); --y: var(--z, 5px); width: var(--z, 1px) }",
        "p",
    );
    assert_eq!(first.width(), Sizing::Fixed(Length::Pixels(1.0)));
    assert_eq!(mirrored.width(), Sizing::Fixed(Length::Pixels(1.0)));
}

/// `--c` closes a cycle (`--c → --b → --a → --c`) that a resolution starting
/// from `--a` never walks into: it is still invalid, while `--d`, which only
/// points into the cycle, takes its fallback.
#[test]
fn every_member_of_a_cycle_is_invalid_even_one_reached_after_the_cycle_was_found() {
    let sheet = "p { --a: var(--b) var(--c); --b: var(--a); --c: var(--b, 5px); \
                 --d: var(--b, 7px); width: var(--c, 3px); height: var(--d) }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(paragraph.width(), Sizing::Fixed(Length::Pixels(3.0)));
    assert_eq!(paragraph.height(), Sizing::Fixed(Length::Pixels(7.0)));
}

#[test]
fn the_initial_keyword_on_a_custom_property_removes_it() {
    let sheet = "div { --c: red } p { --c: initial; color: var(--c, blue) }";
    assert_eq!(style_of(sheet, "p").color(), BLUE);
}

#[test]
fn a_custom_property_substitutes_its_references_where_it_is_declared() {
    // CSS Variables L1 §2: the computed value of `--a` on `html` is `1px`, and
    // that computed value is what the `p` inherits — the `div`'s own `--b`
    // does not reach back into it.
    let sheet = "html { --a: var(--b); --b: 1px } div { --b: 2px } p { width: var(--a) }";
    assert_eq!(
        style_of(sheet, "p").width(),
        Sizing::Fixed(Length::Pixels(1.0))
    );
}

/// `--v0: var(--v1); …; --v{links - 1}: var(--v{links});` — `--v{links}` is
/// left to the caller.
fn linear_chain(links: usize) -> String {
    let mut declarations = String::new();
    for (link, next) in (1..=links).enumerate() {
        write!(declarations, " --v{link}: var(--v{next});").unwrap();
    }
    declarations
}

#[test]
fn a_hundred_thousand_link_chain_ending_undefined_leaves_the_property_unset() {
    let sheet = format!(
        "p {{ width: 50px }} #inner {{ {} width: var(--v0) }}",
        linear_chain(LONG_CHAIN_LINKS)
    );
    assert_eq!(style_of(&sheet, "p").width(), Sizing::Auto);
}

#[test]
fn a_hundred_thousand_link_chain_with_a_defined_leaf_resolves() {
    let sheet = format!(
        "#inner {{ {} --v{LONG_CHAIN_LINKS}: 7px; width: var(--v0) }}",
        linear_chain(LONG_CHAIN_LINKS)
    );
    assert_eq!(
        style_of(&sheet, "p").width(),
        Sizing::Fixed(Length::Pixels(7.0))
    );
}

#[test]
fn a_hundred_thousand_member_cycle_leaves_the_property_unset() {
    let sheet = format!(
        "p {{ width: 50px }} #inner {{ {} --v{LONG_CHAIN_LINKS}: var(--v0); width: var(--v0) }}",
        linear_chain(LONG_CHAIN_LINKS)
    );
    assert_eq!(style_of(&sheet, "p").width(), Sizing::Auto);
}

/// Nesting that would overflow this thread's stack if substitution recursed.
/// The parser refuses such a sheet, but the public API takes any string.
#[test]
fn deeply_nested_fallbacks_substitute_on_a_small_stack() {
    const LEVELS: usize = 8_000;
    let value = format!(
        "{}5px{}",
        "var(--missing, ".repeat(LEVELS),
        ")".repeat(LEVELS)
    );
    // A rescan per call costs seconds here; the parser's own step count only
    // sees what it reads through its iterator.
    let started = Instant::now();
    let substituted = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || substitute_variables(&value, &CustomPropertiesMap::new()))
        .unwrap()
        .join()
        .unwrap();
    assert!(started.elapsed() < HOSTILE_CHAIN_BUDGET);
    assert_eq!(substituted, Ok("5px".to_owned()));
}

#[test]
fn a_function_inside_a_fallback_does_not_close_the_var_call() {
    let paragraph = style_of("p { --c: red; color: var(--c, rgb(0, 0, 255)) }", "p");
    assert_eq!(paragraph.color(), RED);
}

/// An oversized value is never read, so it closes no cycle.
#[test]
fn an_oversized_value_contributes_no_references() {
    let oversized = format!("--a: var(--a) {}", "x".repeat(MAX_VAR_VALUE_BYTES));
    let map = parse_custom_properties_block(&oversized).unwrap();
    let name = VariableName::new("--a").unwrap();
    assert_eq!(
        resolve_variable(&name, &map),
        Err(VariableError::ExpansionLimit {
            limit_bytes: MAX_VAR_VALUE_BYTES
        })
    );
}

#[test]
fn a_var_value_at_the_size_cap_substitutes_and_one_byte_more_does_not() {
    let map = parse_custom_properties_block("--w: 1px").unwrap();
    let largest = format!("var(--w,{}7px)", " ".repeat(MAX_VAR_VALUE_BYTES - 12));
    assert_eq!(largest.len(), MAX_VAR_VALUE_BYTES);
    assert_eq!(substitute_variables(&largest, &map), Ok("1px".to_owned()));
    let oversized = format!("{largest} ");
    assert_eq!(
        substitute_variables(&oversized, &map),
        Err(VariableError::ExpansionLimit {
            limit_bytes: MAX_VAR_VALUE_BYTES
        })
    );
    // Without a `var()` only the output cap applies, however long the value.
    let literal = "a".repeat(MAX_VAR_VALUE_BYTES + 1);
    assert_eq!(
        substitute_variables(&literal, &map),
        Err(VariableError::ExpansionLimit {
            limit_bytes: MAX_SUBSTITUTED_BYTES
        })
    );
}

/// The cap applies to a custom property and to an ordinary declaration alike.
/// The unused fallbacks only make the values long.
#[test]
fn an_oversized_var_value_in_a_sheet_is_invalid_and_a_literal_one_is_kept() {
    let padding = "a".repeat(MAX_VAR_VALUE_BYTES);
    let sheet = format!(
        "p {{ --w: 7px; --huge: var(--w,{padding}); \
         width: var(--huge, 1px); height: var(--w,{padding}) }}"
    );
    let paragraph = style_of(&sheet, "p");
    assert_eq!(paragraph.width(), Sizing::Fixed(Length::Pixels(1.0)));
    assert_eq!(paragraph.height(), Sizing::Auto);
}

/// `--big` holds 64 000 bytes, and each of the `aliases` copies them.
fn aliases_of_a_large_value(aliases: usize) -> String {
    let large = "a".repeat(64_000);
    let mut declarations = format!("--big: {large};");
    for alias in 0..aliases {
        write!(declarations, " --alias{alias}: var(--big);").unwrap();
    }
    declarations
}

/// 4 MiB holds 65 copies of 64 000 bytes, not 66.
#[test]
fn an_element_within_its_substitution_budget_keeps_every_value() {
    let sheet = format!(
        "p {{ {} --small: var(--w); --w: 7px; width: var(--small) }}",
        aliases_of_a_large_value(65)
    );
    assert_eq!(
        style_of(&sheet, "p").width(),
        Sizing::Fixed(Length::Pixels(7.0))
    );
}

/// Past the budget every `var()`-bearing property of the element is invalid,
/// whichever way its name sorts; literal and inherited ones stay.
#[test]
fn an_element_past_its_substitution_budget_loses_every_referencing_value() {
    let sheet = format!(
        "div {{ --up: blue }} p {{ {} --aaa: var(--w); --zzz: var(--w); --w: 7px; --lit: red; \
         width: var(--aaa, 1px); height: var(--zzz, 2px); color: var(--lit) }} \
         span {{ color: var(--up) }}",
        aliases_of_a_large_value(66)
    );
    let resolved = Resolved::new(&sheet, InlineStyles::default());
    let paragraph = resolved.style("p");
    assert_eq!(paragraph.width(), Sizing::Fixed(Length::Pixels(1.0)));
    assert_eq!(paragraph.height(), Sizing::Fixed(Length::Pixels(2.0)));
    assert_eq!(paragraph.color(), RED);
    assert_eq!(resolved.style("span").color(), BLUE);
}

#[test]
fn a_doubling_reference_chain_fails_fast_with_the_expansion_limit() {
    let map: CustomPropertiesMap =
        parse_custom_properties_block(&doubling_chain(HOSTILE_CHAIN_DEPTH)).unwrap();
    let deepest = VariableName::new(&format!("--v{HOSTILE_CHAIN_DEPTH}")).unwrap();
    let started = Instant::now();
    let resolution = resolve_variable(&deepest, &map);
    let substitution = substitute_variables(&format!("var({deepest})"), &map);
    assert!(started.elapsed() < HOSTILE_CHAIN_BUDGET);
    let expected = VariableError::ExpansionLimit {
        limit_bytes: MAX_SUBSTITUTED_BYTES,
    };
    assert_eq!(resolution, Err(expected.clone()));
    assert_eq!(substitution, Err(expected));
}

#[test]
fn a_doubling_reference_chain_in_a_sheet_leaves_the_property_unset() {
    let sheet = format!(
        "p {{ width: 50px }} #inner {{ {} width: var(--v{HOSTILE_CHAIN_DEPTH}) }}",
        doubling_chain(HOSTILE_CHAIN_DEPTH)
    );
    let started = Instant::now();
    let paragraph = style_of(&sheet, "p");
    assert!(started.elapsed() < HOSTILE_CHAIN_BUDGET);
    assert_eq!(paragraph.width(), Sizing::Auto);
}

#[test]
fn a_shallow_chain_below_the_cap_still_resolves() {
    let map = parse_custom_properties_block(&doubling_chain(3)).unwrap();
    let deepest = VariableName::new("--v3").unwrap();
    assert_eq!(resolve_variable(&deepest, &map).unwrap(), "x x x x x x x x");
}

// ---- logical properties (CSS Logical L1) -----------------------------------

#[test]
fn a_logical_margin_maps_through_a_direction_declared_after_it() {
    let outer = style_of("div { margin-inline-start: 10px; direction: rtl }", "div");
    assert_eq!(
        outer.margin().right(),
        css::Sizing::Fixed(Length::Pixels(10.0))
    );
    assert_eq!(outer.margin().left(), css::Sizing::Fixed(Length::ZERO));
}

#[test]
fn a_logical_margin_maps_through_a_direction_from_a_stronger_rule() {
    let outer = style_of(
        "div { margin-inline-start: 10px } #outer { direction: rtl }",
        "div",
    );
    assert_eq!(
        outer.margin().right(),
        css::Sizing::Fixed(Length::Pixels(10.0))
    );
    assert_eq!(outer.margin().left(), css::Sizing::Fixed(Length::ZERO));
}

#[test]
fn writing_mode_initial_takes_effect() {
    let sheet = "div { writing-mode: vertical-rl } \
                 p { writing-mode: initial; margin-block-start: 10px }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(
        paragraph.margin().top(),
        css::Sizing::Fixed(Length::Pixels(10.0))
    );
    assert_eq!(paragraph.margin().right(), css::Sizing::Fixed(Length::ZERO));
}

#[test]
fn direction_inherit_takes_effect() {
    let sheet = "div { direction: rtl } p { direction: ltr } \
                 #inner { direction: inherit; margin-inline-start: 10px }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(paragraph.logical().context().direction(), Direction::Rtl);
    assert_eq!(
        paragraph.margin().right(),
        css::Sizing::Fixed(Length::Pixels(10.0))
    );
    assert_eq!(paragraph.margin().left(), css::Sizing::Fixed(Length::ZERO));
}

#[test]
fn margin_inline_start_initial_takes_effect() {
    let sheet = "p { margin-inline-start: 10px } #inner { margin-inline-start: initial }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(paragraph.margin().left(), css::Sizing::Fixed(Length::ZERO));
    assert_eq!(
        paragraph.logical().margin().inline_start(),
        css::Sizing::Fixed(Length::ZERO)
    );
}

#[test]
fn margin_inline_start_inherit_reads_the_parent_through_its_own_direction() {
    // The parent's inline-start is its left; the right-to-left child's
    // inline-start is its right — `inherit` carries the value across.
    let sheet = "div { margin-inline-start: 7px } \
                 p { direction: rtl; margin-inline-start: inherit }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(
        paragraph.margin().right(),
        css::Sizing::Fixed(Length::Pixels(7.0))
    );
    assert_eq!(paragraph.margin().left(), css::Sizing::Fixed(Length::ZERO));
}

#[test]
fn inset_and_size_logical_keywords_take_effect() {
    let sheet = "p { inset-inline-start: 4px; inline-size: 30px } \
                 #inner { inset-inline-start: initial; inline-size: initial }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(paragraph.position().left(), Sizing::Auto);
    assert_eq!(paragraph.width(), Sizing::Auto);
}

#[test]
fn flow_relative_box_values_are_not_inherited_but_the_writing_context_is() {
    let paragraph = style_of("div { direction: rtl; margin-inline-start: 5px }", "p");
    assert_eq!(
        paragraph.logical().margin().inline_start(),
        css::Sizing::Fixed(Length::ZERO)
    );
    assert_eq!(paragraph.logical().context().direction(), Direction::Rtl);
}

// ---- text values relative to the right thing --------------------------------

#[test]
fn bolder_is_relative_to_the_parent_weight_not_the_ua_bold() {
    let heading = style_of("h1 { font-weight: bolder }", "h1");
    assert_eq!(heading.text_advance().font_weight(), FontWeight::BOLD);
}

#[test]
fn lighter_is_relative_to_the_parent_weight_not_the_ua_bold() {
    let heading = style_of("h1 { font-weight: lighter }", "h1");
    assert_eq!(
        heading.text_advance().font_weight(),
        FontWeight::new(100).unwrap()
    );
}

#[test]
fn an_em_line_height_is_inherited_as_an_absolute_length() {
    let sheet = "div { font-size: 10px; line-height: 2em } span { font-size: 20px }";
    let span = style_of(sheet, "span");
    assert_eq!(
        span.text_advance().line_height().resolve_to_au(sized(20)),
        Some(au(20))
    );
}

#[test]
fn a_percentage_line_height_is_inherited_as_an_absolute_length() {
    let sheet = "div { font-size: 10px; line-height: 150% } span { font-size: 20px }";
    let span = style_of(sheet, "span");
    assert_eq!(
        span.text_advance().line_height().resolve_to_au(sized(20)),
        Some(au(15))
    );
}

#[test]
fn a_unitless_line_height_still_scales_with_the_descendant_font_size() {
    let sheet = "div { font-size: 10px; line-height: 2 } span { font-size: 20px }";
    let span = style_of(sheet, "span");
    assert_eq!(
        span.text_advance().line_height().resolve_to_au(sized(20)),
        Some(au(40))
    );
}

#[test]
fn em_spacings_are_inherited_as_absolute_lengths() {
    let sheet = "div { font-size: 10px; letter-spacing: 0.5em; word-spacing: 1em } \
                 span { font-size: 20px }";
    let text_advance = style_of(sheet, "span").text_advance();
    assert_eq!(
        text_advance.letter_spacing().resolve_to_au(sized(20)),
        Some(au(5))
    );
    assert_eq!(
        text_advance.word_spacing().resolve_to_au(sized(20)),
        Some(au(10))
    );
}

#[test]
fn an_em_line_height_resolves_against_the_element_own_computed_font_size() {
    // The `p`'s font size is `2em` of the `div`'s `10px`: `20px`, so its own
    // `1em` line height computes to `20px`, which the `span` inherits.
    let sheet = "div { font-size: 10px } p { font-size: 2em; line-height: 1em } \
                 span { font-size: 40px }";
    let span = style_of(sheet, "span");
    assert_eq!(
        span.text_advance().line_height().resolve_to_au(sized(40)),
        Some(au(20))
    );
}

/// `font-size` inherits as its computed value (CSS Fonts 4 §2.5): the
/// descendants of `font-size: 2em` inherit `32px`, not a `2em` they would
/// resolve again against `32px`.
#[test]
fn an_em_font_size_is_inherited_as_an_absolute_size() {
    let sheet = "div { font-size: 2em } span { letter-spacing: 0.25em }";
    let span = style_of(sheet, "span");
    assert_eq!(span.font_size(), Length::Pixels(32.0));
    assert_eq!(
        span.text_advance()
            .letter_spacing()
            .resolve_to_au(sized(32)),
        Some(au(8))
    );
}

// ---- legacy aliases ---------------------------------------------------------

#[test]
fn the_legacy_gap_and_word_wrap_aliases_reach_the_cascade() {
    let sheet = "p { grid-row-gap: 3px; grid-column-gap: 4px } \
                 span { grid-gap: 10px; word-wrap: break-word }";
    let paragraph = style_of(sheet, "p");
    assert_eq!(paragraph.grid().row_gap(), Length::Pixels(3.0));
    assert_eq!(paragraph.grid().column_gap(), Length::Pixels(4.0));
    let span = style_of(sheet, "span");
    assert_eq!(span.grid().row_gap(), Length::Pixels(10.0));
    assert_eq!(span.grid().column_gap(), Length::Pixels(10.0));
    assert_eq!(
        span.text_advance().overflow_wrap(),
        css::domain::computed::text_advance::OverflowWrap::BreakWord
    );
}

// ---- ASCII case-insensitive keywords and var() (CSS Values L4 §4.1, §9) ----

/// The computed style of `<p>` under `p { {declarations} }`.
fn paragraph_style(declarations: &str) -> ComputedStyle {
    style_of(&format!("p {{ {declarations} }}"), "p")
}

/// Declarations to start from, then one declaration in lower case and the
/// same one with its keywords or function name in another case.
const CASES: &[(&str, &str, &str)] = &[
    // border
    ("", "border-style: solid", "border-style: SOLID"),
    ("", "border-top-style: dashed", "border-top-style: DaShEd"),
    ("", "border: 1px solid red", "border: 1px SOLID RED"),
    (
        "border-color: red",
        "border-color: currentcolor",
        "border-color: CurrentColor",
    ),
    ("", "border: thick solid", "border: THICK SOLID"),
    // background
    (
        "",
        "background-repeat: no-repeat",
        "background-repeat: NO-REPEAT",
    ),
    (
        "",
        "background-repeat: repeat no-repeat",
        "background-repeat: Repeat No-Repeat",
    ),
    (
        "",
        "background-repeat: no-repeat no-repeat",
        "background-repeat: No-Repeat no-repeat",
    ),
    ("", "background-size: cover", "background-size: COVER"),
    (
        "background-image: url(a.png)",
        "background-image: none",
        "background-image: NONE",
    ),
    (
        "",
        "background-position: right bottom",
        "background-position: RIGHT BOTTOM",
    ),
    // shadow
    (
        "",
        "box-shadow: inset 1px 1px red",
        "box-shadow: INSET 1px 1px RED",
    ),
    // text
    ("", "text-align: center", "text-align: CENTER"),
    ("", "text-transform: uppercase", "text-transform: UPPERCASE"),
    // grid
    ("", "grid-auto-flow: row dense", "grid-auto-flow: ROW DENSE"),
    // logical
    ("", "writing-mode: vertical-rl", "writing-mode: VERTICAL-RL"),
    ("", "direction: rtl", "direction: RTL"),
    // layout values
    ("", "display: flex", "display: FLEX"),
    ("width: 50px", "width: auto", "width: AUTO"),
    // var()
    ("--w: 7px", "width: var(--w)", "width: VAR(--w)"),
    (
        "--b: 7px; --a: var(--b)",
        "width: var(--a)",
        "width: Var(--a)",
    ),
    (
        "--b: 7px",
        "--a: var(--b); width: var(--a)",
        "--a: VAR(--b); width: var(--a)",
    ),
    ("", "width: var(--none, 7px)", "width: VAR(--none, 7px)"),
    (
        "--w: 7px",
        "width: var(--none, var(--w))",
        "width: var(--none, VAR(--w))",
    ),
    (
        "",
        "border-style: var(--none, solid)",
        "border-style: VAR(--none, SOLID)",
    ),
];

#[test]
fn keywords_and_var_cascade_identically_in_any_ascii_case() {
    for (start, lower, mixed) in CASES {
        let expected = paragraph_style(&format!("{start}; {lower}"));
        assert_ne!(expected, paragraph_style(start), "`{lower}` has no effect");
        assert_eq!(
            paragraph_style(&format!("{start}; {mixed}")),
            expected,
            "{mixed}"
        );
    }
}

#[test]
fn an_upper_case_var_still_names_its_property_case_sensitively() {
    let style = paragraph_style("--w: 7px; width: 50px; width: VAR(--W, 9px)");
    assert_eq!(style, paragraph_style("width: 9px"));
}

#[test]
fn a_longer_function_name_ending_in_var_is_not_a_var_call() {
    let map = parse_custom_properties_block("--w: 7px").unwrap();
    for value in ["myvar(--w)", "-var(--w)", "_VAR(--w)"] {
        assert_eq!(substitute_variables(value, &map).unwrap(), value);
        assert!(!VariableValue::new(value).contains_var(), "{value}");
    }
}

#[test]
fn var_inside_a_string_is_not_a_var_call() {
    assert!(!VariableValue::new(r#""var(--w)""#).contains_var());
    assert!(!VariableValue::new("'VAR(--w)'").contains_var());
    assert!(VariableValue::new(r#""it's" VAR(--w)"#).contains_var());
    assert!(VariableValue::new("calc(VAR(--w))").contains_var());
}

// ---- per-side border shorthands and line widths (#65) ----------------------

/// Top, right, bottom, left computed border widths in px.
fn border_widths(declarations: &str) -> [Length; 4] {
    let widths = paragraph_style(declarations).border();
    [widths.top(), widths.right(), widths.bottom(), widths.left()]
}

const fn px(pixels: f32) -> Length {
    Length::Pixels(pixels)
}

#[test]
fn a_side_shorthand_sets_its_own_side_only() {
    let style = paragraph_style("border-bottom: 2px solid red");
    let visual = style.visual();
    let styles = visual.border_styles();

    assert_eq!(
        border_widths("border-bottom: 2px solid red"),
        [px(3.0), px(3.0), px(2.0), px(3.0)]
    );
    assert_eq!(styles.bottom(), BorderStyle::Solid);
    assert_eq!(
        [styles.top(), styles.right(), styles.left()],
        [BorderStyle::None; 3]
    );
    assert_eq!(visual.border_colors().top(), BorderColor::CurrentColor);
    assert_ne!(visual.border_colors().bottom(), BorderColor::CurrentColor);
}

#[test]
fn a_side_shorthand_resets_the_components_it_omits() {
    let style = paragraph_style("border: 9px dotted red; border-left: solid");

    assert_eq!(
        border_widths("border: 9px dotted red; border-left: solid"),
        [px(9.0), px(9.0), px(9.0), px(3.0)]
    );
    assert_eq!(
        style.visual().border_colors().left(),
        BorderColor::CurrentColor
    );
    assert_eq!(style.visual().border_styles().left(), BorderStyle::Solid);
}

#[test]
fn a_side_shorthand_takes_css_wide_keywords() {
    assert_eq!(
        border_widths("border: 9px solid; border-top: initial"),
        [px(3.0), px(9.0), px(9.0), px(9.0)]
    );
    let inherited = style_of("div { border: 7px solid } p { border-right: inherit }", "p");
    assert_eq!(inherited.border().right(), px(7.0));
    assert_eq!(
        inherited.visual().border_styles().right(),
        BorderStyle::Solid
    );
    assert_eq!(inherited.visual().border_styles().left(), BorderStyle::None);
}

#[test]
fn a_side_shorthand_with_an_unknown_component_is_dropped() {
    assert_eq!(
        paragraph_style("border-top: 2px wavy red"),
        paragraph_style("")
    );
}

#[test]
fn every_border_width_property_reads_the_line_width_keywords() {
    assert_eq!(
        border_widths("border-width: thin MEDIUM Thick 2px"),
        [px(1.0), px(3.0), px(5.0), px(2.0)]
    );
    assert_eq!(
        border_widths(
            "border-top-width: thick; border-right-width: thin; \
             border-bottom-width: thick; border-left-width: thin"
        ),
        [px(5.0), px(1.0), px(5.0), px(1.0)]
    );
    assert_eq!(
        border_widths("border-block-width: thin thick; border-inline-width: thick"),
        [px(1.0), px(5.0), px(5.0), px(5.0)]
    );
    assert_eq!(
        border_widths(
            "border-block-start-width: thick; border-block-end-width: thin; \
             border-inline-start-width: thin; border-inline-end-width: thick"
        ),
        [px(5.0), px(5.0), px(1.0), px(1.0)]
    );
}

#[test]
fn margins_and_paddings_do_not_read_line_width_keywords() {
    assert_eq!(
        paragraph_style("margin-top: thick; padding: thin; margin-inline: medium"),
        paragraph_style("")
    );
}

#[test]
fn the_initial_border_width_is_medium_even_without_a_style() {
    let medium = [px(3.0); 4];
    assert_eq!(border_widths(""), medium);
    assert_eq!(border_widths("border: red"), medium);
    assert_eq!(border_widths("border: none"), medium);
    assert_eq!(
        border_widths("border-width: 9px; border-width: initial"),
        medium
    );
    assert_eq!(border_widths("border-left-width: initial"), medium);
}

// ---- comments before var(), line widths (#464) -----------------------------

#[test]
fn a_comment_before_var_does_not_glue_it_to_what_precedes() {
    let paragraph = style_of(
        "p { --c: #f00; --m: 7px; border: 4px solid/**/var(--c); margin: 0/**/var(--m) }",
        "p",
    );
    assert_eq!(paragraph.border().top(), Length::Pixels(4.0));
    assert_eq!(
        paragraph.visual().border_colors().top(),
        BorderColor::Color(RED)
    );
    assert_eq!(
        paragraph.margin().right(),
        Sizing::Fixed(Length::Pixels(7.0))
    );
}

/// Every border and outline property that takes a `<line-width>`, with the
/// edge to read it back from.
const WIDTH_PROPERTIES: [&str; 12] = [
    "border",
    "border-top",
    "border-width",
    "border-top-width",
    "border-block",
    "border-inline",
    "border-block-width",
    "border-inline-width",
    "border-block-start",
    "border-block-start-width",
    "border-inline-start-width",
    "border-block-end-width",
];

#[test]
fn a_negative_or_percentage_line_width_keeps_the_earlier_declaration() {
    for property in WIDTH_PROPERTIES {
        for invalid in ["5%", "-6px"] {
            let sheet = format!("p {{ border: 4px solid blue; {property}: {invalid} solid red }}");
            let paragraph = style_of(&sheet, "p");
            let border = paragraph.border();
            assert_eq!(
                [border.top(), border.right(), border.bottom(), border.left()],
                [Length::Pixels(4.0); 4],
                "{property}: {invalid}"
            );
        }
    }
}

#[test]
fn a_negative_or_percentage_outline_width_keeps_the_earlier_declaration() {
    for declaration in [
        "outline-width: 5%",
        "outline-width: -6px",
        "outline: 5% solid red",
        "outline: -6px solid red",
    ] {
        let sheet = format!("p {{ outline: 4px solid blue; {declaration} }}");
        let outline = style_of(&sheet, "p").outline();
        assert_eq!(outline.width(), Length::Pixels(4.0), "{declaration}");
    }
}

/// Width, style and colour of the four sides, top first.
const fn sides_of(style: &ComputedStyle) -> [(Length, BorderStyle, BorderColor); 4] {
    let widths = style.border();
    let styles = style.visual().border_styles();
    let colors = style.visual().border_colors();
    [
        (widths.top(), styles.top(), colors.top()),
        (widths.right(), styles.right(), colors.right()),
        (widths.bottom(), styles.bottom(), colors.bottom()),
        (widths.left(), styles.left(), colors.left()),
    ]
}

const SIDE_SHORTHANDS: [&str; 4] = ["border-top", "border-right", "border-bottom", "border-left"];

#[test]
fn each_side_shorthand_sets_its_own_side_only() {
    let base = "p { border: 1px solid blue }";
    let untouched = sides_of(&style_of(base, "p"))[0];
    let expected = (
        Length::Pixels(7.0),
        BorderStyle::Dashed,
        BorderColor::Color(RED),
    );
    for (side, property) in SIDE_SHORTHANDS.iter().enumerate() {
        let sheet = format!("{base} p {{ {property}: 7px dashed red }}");
        let mut sides = [untouched; 4];
        sides[side] = expected;
        assert_eq!(sides_of(&style_of(&sheet, "p")), sides, "{property}");
    }
}

#[test]
fn each_side_shorthand_inherits_its_own_side_only() {
    let base = "div { border-style: solid dashed dotted double; border-width: 1px 2px 3px 4px; \
                border-color: red blue green red } p { border: 9px solid blue }";
    let parent = sides_of(&style_of(base, "div"));
    let own = sides_of(&style_of(base, "p"))[0];
    for (side, property) in SIDE_SHORTHANDS.iter().enumerate() {
        let sheet = format!("{base} p {{ {property}: inherit }}");
        let mut sides = [own; 4];
        sides[side] = parent[side];
        assert_eq!(sides_of(&style_of(&sheet, "p")), sides, "{property}");
    }
}

// ---- <integer> (#464) ------------------------------------------------------

#[test]
fn a_number_that_is_not_written_as_an_integer_is_not_one() {
    for not_an_integer in ["2.0", "1e2"] {
        let sheet = format!(
            "p {{ order: 7; z-index: 7; grid-row-start: 7 }} \
             p {{ order: {not_an_integer}; z-index: {not_an_integer}; \
             grid-row-start: {not_an_integer} }}"
        );
        let paragraph = style_of(&sheet, "p");
        let kept = style_of("p { order: 7; z-index: 7; grid-row-start: 7 }", "p");
        assert_eq!(
            paragraph.flex().order(),
            kept.flex().order(),
            "{not_an_integer}"
        );
        assert_eq!(
            paragraph.position().z_index(),
            kept.position().z_index(),
            "{not_an_integer}"
        );
        assert_eq!(paragraph.grid(), kept.grid(), "{not_an_integer}");
    }
}

/// The type survives substitution; an invalid result is then `unset`, not the
/// earlier declaration (CSS Variables L1 §3).
#[test]
fn a_substituted_number_that_is_not_an_integer_is_invalid_at_computed_value_time() {
    let paragraph = style_of("p { --n: 3.0; order: 7; order: var(--n) }", "p");
    assert_eq!(paragraph.flex().order(), style_of("", "p").flex().order());
}

#[test]
fn a_fractional_nth_child_argument_drops_the_rule() {
    for argument in ["1.0", "1e0", "0n+1.0", "1.0n"] {
        let sheet = format!("p:nth-child({argument}) {{ color: red }}");
        assert_ne!(style_of(&sheet, "p").color(), RED, "{argument}");
    }
    let sheet = "p:nth-child(1) { color: red }";
    assert_eq!(style_of(sheet, "p").color(), RED);
}

/// Any two tokens a comment separated would read as one once it is gone.
#[test]
fn a_comment_between_two_names_or_numbers_keeps_them_apart() {
    let paragraph = style_of("p { margin: 1px/**/2px; border: 4px/**/solid red }", "p");
    let margin = paragraph.margin();
    assert_eq!(margin.top(), Sizing::Fixed(Length::Pixels(1.0)));
    assert_eq!(margin.right(), Sizing::Fixed(Length::Pixels(2.0)));
    assert_eq!(paragraph.border().top(), Length::Pixels(4.0));
    assert_eq!(paragraph.visual().border_styles().top(), BorderStyle::Solid);
}

// ---- :root (Selectors L4 §8.2) ---------------------------------------------

#[test]
fn custom_properties_declared_on_the_root_reach_a_descendant() {
    let paragraph = style_of(":root { --a: 10px } p { margin: var(--a) }", "p");
    assert_eq!(
        paragraph.margin().top(),
        Sizing::Fixed(Length::Pixels(10.0))
    );
}

#[test]
fn root_wins_over_the_html_type_selector_in_either_order() {
    for sheet in [
        ":root { color: red } html { color: blue }",
        "html { color: blue } :root { color: red }",
    ] {
        assert_eq!(style_of(sheet, "html").color(), RED, "{sheet}");
    }
}

// ---- substituted values stay apart (CSS Variables L1 §3) -------------------

const GLUE_VARIABLES: &str = "html { --a: 10px; --b: 40px; --c: solid; --n: 10 }";

#[test]
fn values_written_without_a_space_stay_two_values() {
    for margin in [
        "var(--a)var(--b)",
        "var(--a)/**/var(--b)",
        "var(--no, 10px)var(--no, 40px)",
    ] {
        let sheet = format!("{GLUE_VARIABLES} p {{ margin: {margin} }}");
        let paragraph = style_of(&sheet, "p");
        assert_eq!(
            paragraph.margin().top(),
            Sizing::Fixed(Length::Pixels(10.0)),
            "{margin}"
        );
        assert_eq!(
            paragraph.margin().right(),
            Sizing::Fixed(Length::Pixels(40.0)),
            "{margin}"
        );
    }
}

#[test]
fn a_keyword_and_a_colour_after_a_var_stay_apart() {
    let sheet = format!("{GLUE_VARIABLES} p {{ border: 4px var(--c)/**/blue }}");
    let paragraph = style_of(&sheet, "p");
    assert_eq!(
        sides_of(&paragraph),
        [(
            Length::Pixels(4.0),
            BorderStyle::Solid,
            BorderColor::Color(BLUE)
        ); 4]
    );
}

#[test]
fn a_custom_property_built_from_two_calls_keeps_two_values() {
    let sheet =
        format!("{GLUE_VARIABLES} div {{ --m: var(--a)var(--b) }} p {{ margin: var(--m) }}");
    let paragraph = style_of(&sheet, "p");
    assert_eq!(
        paragraph.margin().right(),
        Sizing::Fixed(Length::Pixels(40.0))
    );
}

#[test]
fn a_number_and_a_unit_never_become_one_dimension() {
    let sheet = format!("{GLUE_VARIABLES} p {{ margin: 3px; margin: var(--n)px }}");
    // Invalid at computed-value time: `unset`, not the earlier declaration.
    assert_eq!(
        style_of(&sheet, "p").margin().top(),
        Sizing::Fixed(Length::ZERO)
    );
}

// ---- logical border shorthands (CSS Logical L1 §4.4) -----------------------

#[test]
fn a_logical_border_shorthand_reads_the_values_a_side_shorthand_reads() {
    let base = "p { border: 1px solid blue }";
    for value in [
        "-4px none red",
        "5% none",
        "rgb(0, 0, 0) 4px solid",
        "7px dashed red",
        "none",
        "thick double",
    ] {
        let physical = sides_of(&style_of(
            &format!("{base} p {{ border-top: {value} }}"),
            "p",
        ))[0];
        let untouched = sides_of(&style_of(base, "p"))[0];
        for (property, sides) in [
            ("border-block", [physical, untouched, physical, untouched]),
            ("border-inline", [untouched, physical, untouched, physical]),
        ] {
            let sheet = format!("{base} p {{ {property}: {value} }}");
            assert_eq!(
                sides_of(&style_of(&sheet, "p")),
                sides,
                "{property}: {value}"
            );
        }
    }
}

#[test]
fn a_logical_border_shorthand_follows_the_writing_mode() {
    let paragraph = style_of(
        "p { writing-mode: vertical-rl; border-block: 2px solid red }",
        "p",
    );
    let set = (
        Length::Pixels(2.0),
        BorderStyle::Solid,
        BorderColor::Color(RED),
    );
    let sides = sides_of(&paragraph);
    assert_eq!([sides[1], sides[3]], [set, set]);
    assert_eq!(sides[0].1, BorderStyle::None);
}

#[test]
fn a_logical_border_shorthand_takes_css_wide_keywords() {
    let base = "div { border: 7px dashed red } p { border: 9px solid blue }";
    let parent = sides_of(&style_of(base, "div"))[0];
    let own = sides_of(&style_of(base, "p"))[0];
    let inherited = style_of(&format!("{base} p {{ border-inline: inherit }}"), "p");
    assert_eq!(sides_of(&inherited), [own, parent, own, parent]);
    let reset = style_of(&format!("{base} p {{ border-block: initial }}"), "p");
    let initial = sides_of(&ComputedStyle::initial())[0];
    assert_eq!(sides_of(&reset), [initial, own, initial, own]);
}
