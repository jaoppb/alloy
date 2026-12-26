//! Hostile markup parses in time roughly linear in its size (issue #166).
//!
//! Each case takes well under a second in a release build. The bound here is far above that, so a
//! loaded debug runner cannot trip it, and far below what a quadratic scan of these sizes costs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use dom::{DomTree, NodeId, NodeKind};
use html::TagName;

const BOUND: Duration = Duration::from_secs(30);
const COUNT: usize = 100_000;

fn parse(source: &str) -> DomTree {
    let started = Instant::now();
    let tree = dom::parse(source).unwrap().into_tree();
    let elapsed = started.elapsed();
    let excerpt: String = source.chars().take(60).collect();
    assert!(elapsed < BOUND, "{excerpt:?}… took {elapsed:?}");
    tree
}

fn elements(tree: &DomTree, tag: &TagName) -> Vec<NodeId> {
    tree.descendants(tree.document())
        .filter(|&node| tree.tag(node).is_ok_and(|found| found == tag))
        .collect()
}

fn attribute_count(tree: &DomTree, node: NodeId) -> usize {
    let NodeKind::Element(element) = tree.node_kind(node).unwrap() else {
        panic!("not an element");
    };
    element.attributes().iter().count()
}

fn attribute_names(count: usize, prefix: &str) -> String {
    let mut names = String::new();
    for index in 0..count {
        write!(names, " {prefix}{index}").expect("writing to a String");
    }
    names
}

#[test]
fn a_tag_with_100k_distinct_attributes_keeps_the_first_of_them() {
    let tree = parse(&format!("<div{}>x", attribute_names(COUNT, "a")));
    let div = elements(&tree, &TagName::div())[0];
    assert_eq!(attribute_count(&tree, div), html::MAX_ATTRIBUTES_PER_TAG);
}

#[test]
fn nesting_100k_deep_is_not_capped() {
    for tag in [TagName::div(), TagName::span()] {
        let tree = parse(&format!("<{}>", tag.as_str()).repeat(COUNT));
        assert_eq!(elements(&tree, &tag).len(), COUNT);
    }
}

#[test]
fn every_scope_lookup_on_a_deep_stack_is_cheap() {
    // Each tail makes the tree builder ask one question about the whole stack.
    let tails = [
        "<li></li>",
        "<dd></dd>",
        "<input>",
        "<p></p>",
        "</p>",
        "</em>",
        "</span><span>",
    ];
    for tail in tails {
        let source = format!("{}{}", "<span>".repeat(COUNT), tail.repeat(COUNT));
        parse(&source);
    }
}

#[test]
fn a_deep_template_in_the_head_is_cheap() {
    let source = format!("<head><template>{}", "<span></em>".repeat(COUNT));
    parse(&source);
}

#[test]
fn merging_the_attributes_of_repeated_body_tags_is_cheap() {
    const TAGS: usize = 1_000;
    let mut source = String::new();
    for tag in 0..TAGS {
        let names = attribute_names(100, &format!("t{tag}-"));
        write!(source, "<body{names}>").expect("writing to a String");
    }
    let tree = parse(&source);
    let body = elements(&tree, &TagName::body())[0];
    assert_eq!(
        attribute_count(&tree, body),
        TAGS * 100,
        "the limit is per tag, not per element"
    );
}
