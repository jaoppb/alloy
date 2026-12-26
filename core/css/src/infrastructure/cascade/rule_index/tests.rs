//! The index against a full scan of every rule, and the count of selectors it
//! matches.

#![allow(clippy::unwrap_used)]

use std::fmt::Write;

use super::*;
use crate::application::matching::strongest_match;
use crate::application::snapshot::snapshot;
use crate::infrastructure::parser::parse_stylesheet;

const CASES: usize = 600;

/// A seeded xorshift, so every run draws the same sheets and trees.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let drawn = self.0.checked_rem(u64::try_from(bound).unwrap()).unwrap();
        usize::try_from(drawn).unwrap()
    }

    fn pick(&mut self, choices: &[&'static str]) -> &'static str {
        choices[self.below(choices.len())]
    }
}

/// Zero to two simple selectors after an optional type, so subjects land in
/// every bucket. `A`, `B` and `DIV` probe case.
fn random_compound(random: &mut Random) -> String {
    let mut compound = random.pick(&["", "", "*", "div", "DIV", "p"]).to_owned();
    for _ in 0..random.below(3) {
        compound.push_str(random.pick(&[
            "#a",
            "#b",
            "#A",
            ".a",
            ".b",
            ".B",
            "[id]",
            "[class=a]",
            ":first-child",
            ":nth-child(2n)",
            ":hover",
            ":root",
        ]));
    }
    if compound.is_empty() {
        compound.push('*');
    }
    compound
}

fn random_selector(random: &mut Random) -> String {
    let mut selector = random_compound(random);
    for _ in 0..random.below(3) {
        selector.push_str(random.pick(&[" ", " > ", " + ", " ~ "]));
        selector.push_str(&random_compound(random));
    }
    selector
}

fn random_rule(random: &mut Random) -> String {
    let selectors: Vec<String> = (0..=random.below(3))
        .map(|_| random_selector(random))
        .collect();
    let rule = format!("{} {{ color: red }}", selectors.join(", "));
    if random.below(8) == 0 {
        return format!("@media (min-width: 1px) {{ {rule} }}");
    }
    rule
}

fn random_sheets(random: &mut Random) -> StyleSheetSet {
    let mut sheets = StyleSheetSet::new();
    for origin in [Origin::UserAgent, Origin::User, Origin::Author] {
        let source: String = (0..random.below(8)).map(|_| random_rule(random)).collect();
        sheets.absorb(parse_stylesheet(&source, origin));
    }
    sheets
}

fn random_element(random: &mut Random, depth: usize) -> String {
    let tag = random.pick(&["div", "p", "span"]);
    let id = random.pick(&["", " id=a", " id=b", " id=A"]);
    let class = random.pick(&["", " class=a", " class='b a'", " class='a a'", " class=B"]);
    let children: String = (0..random.below(4_usize.saturating_sub(depth)))
        .map(|_| random_element(random, depth.saturating_add(1)))
        .collect();
    format!("<{tag}{id}{class}>text{children}</{tag}>")
}

fn parsed(markup: &str) -> DomSnapshot {
    let tree = dom::parse(markup).unwrap().into_tree();
    snapshot(&tree, tree.document())
}

/// The definition: every unconditional rule tried against the node.
fn full_scan(
    sheets: &StyleSheetSet,
    node: NodeRef<'_>,
    dom: &DomSnapshot,
) -> Vec<(usize, Origin, Specificity)> {
    sheets
        .rules()
        .enumerate()
        .filter(|(_, (_, rule))| rule.media().is_always())
        .filter_map(|(order, (origin, rule))| {
            strongest_match(rule.selectors(), node, dom)
                .map(|specificity| (order, origin, specificity))
        })
        .collect()
}

#[test]
fn the_index_selects_what_a_full_scan_selects() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut selected = 0_usize;
    for _ in 0..CASES {
        let sheets = random_sheets(&mut random);
        let markup = format!("<body>{}</body>", random_element(&mut random, 0));
        let dom = parsed(&markup);
        let indexed = IndexedSheets::new(&sheets);
        for node in dom.nodes_in_document_order().filter_map(|id| dom.node(id)) {
            let actual: Vec<_> = indexed
                .matched_rules(node, &dom, |_| {})
                .iter()
                .map(|matched| (matched.order, matched.origin, matched.specificity))
                .collect();
            let expected = full_scan(&sheets, node, &dom);
            assert_eq!(actual, expected, "{markup} against {sheets:?}");
            selected = selected.saturating_add(expected.len());
        }
    }
    assert!(selected > 1000, "the generator must produce matches");
}

/// The selectors matched against the first `<p>` of `markup`.
fn evaluations(sheets: &StyleSheetSet, markup: &str) -> Vec<String> {
    let dom = parsed(markup);
    let node = dom
        .nodes_in_document_order()
        .filter_map(|id| dom.node(id))
        .find(|node| node.tag_str() == Some("p"))
        .unwrap();
    let mut evaluated = Vec::new();
    IndexedSheets::new(sheets).matched_rules(node, &dom, |selector| {
        evaluated.push(selector.to_string());
    });
    evaluated.sort();
    evaluated
}

/// `count` rules for each of id, class and tag keys no node of the tests has.
fn unrelated_rules(count: usize) -> String {
    (0..count).fold(String::new(), |mut source, n| {
        write!(
            source,
            "#i{n} {{ top: 0 }} .c{n} {{ top: 0 }} t{n} {{ top: 0 }}"
        )
        .unwrap();
        source
    })
}

/// `:root` requires no id, class or tag, so every element tries it.
#[test]
fn a_root_selector_is_filed_in_the_universal_bucket() {
    let sheets = parse_stylesheet(":root { top: 0 }", Origin::Author);
    assert_eq!(IndexedSheets::new(&sheets).index.universal.len(), 1);
    assert_eq!(evaluations(&sheets, "<body><p></p></body>"), [":root"]);
}

#[test]
fn only_the_selectors_filed_under_the_nodes_keys_are_matched() {
    let source = "#x, .y, p, *, div > :first-child { top: 0 } .z p.y, p .z { top: 0 }";
    let markup = "<body><p id=x class=y>text</p></body>";
    let few = parse_stylesheet(source, Origin::Author);
    let many = parse_stylesheet(
        &format!("{source} {}", unrelated_rules(5000)),
        Origin::Author,
    );
    // `p .z` is filed under `z`, which the node does not carry.
    let expected = ["#x", "*", ".y", ".z p.y", "div > :first-child", "p"];
    assert_eq!(evaluations(&few, markup), expected);
    assert_eq!(evaluations(&many, markup), expected);
}

#[test]
fn a_repeated_class_name_reads_its_bucket_once() {
    let sheets = parse_stylesheet(".a { top: 0 }", Origin::Author);
    let markup = format!("<body><p class='{}'></p></body>", "a ".repeat(1000));
    assert_eq!(evaluations(&sheets, &markup), [".a"]);
}

#[test]
fn every_selector_is_filed_exactly_once() {
    let source = format!("#a.b, .c.d, div {{ top: 0 }} {}", unrelated_rules(20_000));
    let sheets = parse_stylesheet(&source, Origin::Author);
    let index = IndexedSheets::new(&sheets).index;
    let filed: usize = [&index.ids, &index.classes, &index.tags]
        .into_iter()
        .flat_map(HashMap::values)
        .map(Vec::len)
        .sum();
    assert_eq!(filed.saturating_add(index.universal.len()), 60_003);
}
