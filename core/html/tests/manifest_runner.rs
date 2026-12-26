//! Conformance gate for the declared HTML5 v0.5 cut.
//!
//! Mirrors `core/css/tests/manifest_runner.rs`:
//! Checks three-way consistency between `MANIFEST.md`, the registries in `lib.rs`,
//! and actual parser execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

use html::{
    AttributeList, MAX_ATTRIBUTE_NAME_BYTES, MAX_ATTRIBUTE_VALUE_BYTES, MAX_ATTRIBUTES_PER_TAG,
    MAX_TAG_NAME_BYTES, MockEvent, MockTreeSink, NodeHandle, ParseErrorCode,
    SUPPORTED_PARSE_ERRORS, SUPPORTED_SYNTAX, SUPPORTED_TAGS, parse_with_sink,
};

const MANIFEST_REL: &str = "tests/data/MANIFEST.md";

fn manifest_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(MANIFEST_REL)
}

fn parse_markdown_table_tokens(section_name: &str) -> BTreeSet<String> {
    let content = std::fs::read_to_string(manifest_path()).expect("MANIFEST.md must exist");
    let mut in_section = false;
    let mut tokens = BTreeSet::new();

    for line in content.lines() {
        if line.starts_with("## ") {
            in_section = line.contains(section_name);
            continue;
        }
        if !in_section {
            continue;
        }
        if line.starts_with('|') && !line.contains("---") {
            let parts: Vec<&str> = line.split('|').collect();
            if let Some(raw_token) = parts.get(1) {
                let token = raw_token.trim().trim_matches('`');
                if !token.is_empty() && token != "token" {
                    tokens.insert(token.to_string());
                }
            }
        }
    }

    tokens
}

#[test]
fn manifest_and_tag_registry_match_in_both_directions() {
    let from_manifest = parse_markdown_table_tokens("Tags");
    let from_registry: BTreeSet<String> = SUPPORTED_TAGS.iter().map(|&s| s.to_string()).collect();

    let manifest_only: Vec<_> = from_manifest.difference(&from_registry).collect();
    assert!(
        manifest_only.is_empty(),
        "Tokens in MANIFEST.md under ## Tags missing from SUPPORTED_TAGS: {manifest_only:?}"
    );

    let registry_only: Vec<_> = from_registry.difference(&from_manifest).collect();
    assert!(
        registry_only.is_empty(),
        "Tokens in SUPPORTED_TAGS missing from MANIFEST.md under ## Tags: {registry_only:?}"
    );
}

#[test]
fn manifest_and_syntax_registry_match_in_both_directions() {
    let from_manifest = parse_markdown_table_tokens("Syntax");
    let from_registry: BTreeSet<String> = SUPPORTED_SYNTAX.iter().map(|&s| s.to_string()).collect();

    let manifest_only: Vec<_> = from_manifest.difference(&from_registry).collect();
    assert!(
        manifest_only.is_empty(),
        "Tokens in MANIFEST.md under ## Syntax missing from SUPPORTED_SYNTAX: {manifest_only:?}"
    );

    let registry_only: Vec<_> = from_registry.difference(&from_manifest).collect();
    assert!(
        registry_only.is_empty(),
        "Tokens in SUPPORTED_SYNTAX missing from MANIFEST.md under ## Syntax: {registry_only:?}"
    );
}

fn make_tag_probe(tag: &str) -> String {
    if html::TagName::new(tag).unwrap().is_void() {
        return format!("<{tag}>");
    }
    format!("<{tag}>test</{tag}>")
}

fn events_of(source: &str) -> Vec<MockEvent> {
    let mut sink = MockTreeSink::new();
    parse_with_sink(source, &mut sink)
        .unwrap_or_else(|err| panic!("{source:?} must not abort: {err}"));
    sink.events().to_vec()
}

fn elements_named<'events>(
    events: &'events [MockEvent],
    name: &str,
) -> Vec<(NodeHandle, &'events AttributeList)> {
    events
        .iter()
        .filter_map(|event| match event {
            MockEvent::CreateElement {
                id,
                tag,
                attributes,
                ..
            } if tag == name => Some((*id, attributes)),
            _ => None,
        })
        .collect()
}

fn elements_named_ns<'events>(
    events: &'events [MockEvent],
    name: &str,
) -> Vec<(NodeHandle, html::Namespace, &'events AttributeList)> {
    events
        .iter()
        .filter_map(|event| match event {
            MockEvent::CreateElement {
                id,
                tag,
                namespace,
                attributes,
            } if tag == name => Some((*id, *namespace, attributes)),
            _ => None,
        })
        .collect()
}

fn texts(events: &[MockEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            MockEvent::CreateText { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .collect()
}

fn parent_of(events: &[MockEvent], node: NodeHandle) -> Option<NodeHandle> {
    events.iter().find_map(|event| match event {
        MockEvent::AppendChild { parent, child } if *child == node => Some(*parent),
        _ => None,
    })
}

#[test]
fn every_supported_tag_has_a_passing_probe() {
    for &tag in SUPPORTED_TAGS {
        let events = events_of(&make_tag_probe(tag));
        assert!(
            !elements_named(&events, tag).is_empty(),
            "Tag <{tag}> was parsed but never created"
        );
    }
}

#[test]
fn test_syntax_attributes() {
    let value_of = |source: &str, element: &str, attribute: &str| {
        let events = events_of(source);
        let (_, attributes) = elements_named(&events, element)[0];
        attributes.get_value_str(attribute).map(str::to_owned)
    };

    // double-quoted, single-quoted, unquoted and boolean attributes
    assert_eq!(
        value_of("<div class=\"main\"></div>", "div", "class").as_deref(),
        Some("main")
    );
    assert_eq!(
        value_of("<div class='sidebar'></div>", "div", "class").as_deref(),
        Some("sidebar")
    );
    assert_eq!(
        value_of("<div id=header></div>", "div", "id").as_deref(),
        Some("header")
    );
    assert!(value_of("<input disabled>", "input", "disabled").is_some());
}

#[test]
fn test_syntax_doctype_and_tags() {
    // 1. DOCTYPE
    let events = events_of("<!DOCTYPE html><html><body><p>Hi</p></body></html>");
    for tag in ["html", "body", "p"] {
        assert_eq!(elements_named(&events, tag).len(), 1, "<{tag}>");
    }

    // 2. self-closing tag
    let events = events_of("<br />");
    assert_eq!(elements_named(&events, "br").len(), 1);

    // 3. comments
    let events = events_of("<!-- note --><div></div>");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, MockEvent::CreateComment { .. }))
    );
}

#[test]
fn test_syntax_entities() {
    let events = events_of("<p>&copy; &amp; &#60; &#x3e;</p>");
    let text: String = texts(&events).concat();
    assert!(text.contains('©'));
    assert!(text.contains('&'));
    assert!(text.contains('<'));
    assert!(text.contains('>'));
}

#[test]
fn test_syntax_full_named_reference_table() {
    let events = events_of("<p>&hellip; &euro; &larr; &NotEqualTilde; &copy &#128;</p>");
    let text: String = texts(&events).concat();
    assert_eq!(text, "… € ← \u{2242}\u{338} © €");
}

#[test]
fn test_syntax_attribute_reference_rule() {
    let events = events_of("<a href=\"?q=1&copy=2&amp;x\">y</a>");
    let (_, attributes) = elements_named(&events, "a")[0];
    assert_eq!(attributes.get_value_str("href"), Some("?q=1&copy=2&x"));
}

#[test]
fn test_syntax_rawtext_and_omissions() {
    // 1. script rawtext
    let events = events_of("<script>const markup = '<div>inside</div>';</script>");
    assert!(
        elements_named(&events, "div").is_empty(),
        "<script> rawtext must not parse inner markup as elements"
    );

    // 2. textarea rcdata
    let events = events_of("<textarea><b>bold</b> &amp; text</textarea>");
    assert!(
        elements_named(&events, "b").is_empty(),
        "<textarea> rcdata must not parse inner markup as elements"
    );
    let textarea_texts = texts(&events);
    assert_eq!(
        textarea_texts.as_slice(),
        &["<b>bold</b> & text"],
        "<textarea> rcdata decodes character references and preserves markup as text"
    );

    // 3. title rcdata
    let events = events_of("<title>a <b>b</b> &amp;</title>");
    assert!(
        elements_named(&events, "b").is_empty(),
        "<title> rcdata must not parse inner markup as elements"
    );
    assert_eq!(
        texts(&events).as_slice(),
        &["a <b>b</b> &"],
        "<title> rcdata decodes character references and preserves markup as text"
    );

    // 4. head content keeps head open
    let events = events_of(
        "<head><base href=\"/\"><template><div>x</div></template><title>x</title></head>",
    );
    let head = elements_named(&events, "head")[0].0;
    for name in ["base", "template", "title"] {
        let element = elements_named(&events, name)[0].0;
        assert_eq!(
            parent_of(&events, element),
            Some(head),
            "<{name}> must stay in <head>"
        );
    }
    let template = elements_named(&events, "template")[0].0;
    let div = elements_named(&events, "div")[0].0;
    assert_eq!(
        parent_of(&events, div),
        Some(template),
        "template content must not end <head>"
    );

    // text ends head
    let events = events_of("<head><title>t</title>Hello");
    let body = elements_named(&events, "body")[0].0;
    let hello = events.iter().find_map(|event| match event {
        MockEvent::CreateText { id, content } if content == "Hello" => Some(*id),
        _ => None,
    });
    assert_eq!(
        parent_of(&events, hello.expect("text node")),
        Some(body),
        "text must end <head>"
    );

    // 5. p tag omission
    let events = events_of("<p>First<p>Second");
    let paragraphs = elements_named(&events, "p");
    assert_eq!(paragraphs.len(), 2);
    assert_ne!(parent_of(&events, paragraphs[1].0), Some(paragraphs[0].0));

    // select: a second <select> only closes the first, and <input> closes it
    let events = events_of("<select><select><option>a");
    assert_eq!(elements_named(&events, "select").len(), 1);
    let events = events_of("<select><option>a<input>");
    let select = elements_named(&events, "select")[0].0;
    let input = elements_named(&events, "input")[0].0;
    assert_ne!(parent_of(&events, input), Some(select));

    // 6. li tag omission
    let events = events_of("<ul><li>One<li>Two</ul>");
    let items = elements_named(&events, "li");
    assert_eq!(items.len(), 2);
    assert_ne!(parent_of(&events, items[1].0), Some(items[0].0));
}

#[test]
fn test_syntax_foreign_content() {
    // 1. <svg><path/></svg><p>x</p>
    let events = events_of("<svg><path/></svg><p>x</p>");
    let svgs = elements_named_ns(&events, "svg");
    let paths = elements_named_ns(&events, "path");
    let paragraphs = elements_named_ns(&events, "p");

    assert_eq!(svgs.len(), 1, "svg element created");
    assert_eq!(svgs[0].1, html::Namespace::Svg, "svg namespace is Svg");

    assert_eq!(paths.len(), 1, "path element created");
    assert_eq!(paths[0].1, html::Namespace::Svg, "path namespace is Svg");
    assert_eq!(
        parent_of(&events, paths[0].0),
        Some(svgs[0].0),
        "path is child of svg"
    );

    assert_eq!(paragraphs.len(), 1, "p element created");
    assert_eq!(
        paragraphs[0].1,
        html::Namespace::Html,
        "p namespace is Html"
    );
    assert_ne!(
        parent_of(&events, paragraphs[0].0),
        Some(svgs[0].0),
        "p must not be child of svg"
    );
    assert_eq!(
        parent_of(&events, paragraphs[0].0),
        parent_of(&events, svgs[0].0),
        "p must be sibling of svg"
    );

    // 2. HTML breakout tag inside svg
    let events_breakout = events_of("<svg><path><p>x</p></svg>");
    let paragraphs_breakout = elements_named_ns(&events_breakout, "p");
    let svgs_breakout = elements_named_ns(&events_breakout, "svg");
    assert_eq!(paragraphs_breakout.len(), 1);
    assert_eq!(
        paragraphs_breakout[0].1,
        html::Namespace::Html,
        "breakout p is in Html namespace"
    );
    assert_ne!(
        parent_of(&events_breakout, paragraphs_breakout[0].0),
        Some(svgs_breakout[0].0),
        "breakout p is not child of svg"
    );

    // 3. MathML
    let events_math = events_of("<math><mi>x</mi></math>");
    let maths = elements_named_ns(&events_math, "math");
    let mis = elements_named_ns(&events_math, "mi");
    assert_eq!(maths.len(), 1);
    assert_eq!(
        maths[0].1,
        html::Namespace::MathMl,
        "math is in MathMl namespace"
    );
    assert_eq!(mis.len(), 1);
    assert_eq!(
        mis[0].1,
        html::Namespace::MathMl,
        "mi is in MathMl namespace"
    );
}

#[test]
fn manifest_and_parse_error_registry_match_in_both_directions() {
    let from_manifest = parse_markdown_table_tokens("Parse errors");
    let from_registry: BTreeSet<String> = SUPPORTED_PARSE_ERRORS
        .iter()
        .map(|&code| code.to_string())
        .collect();

    let manifest_only: Vec<_> = from_manifest.difference(&from_registry).collect();
    assert!(
        manifest_only.is_empty(),
        "Codes in MANIFEST.md under ## Parse errors missing from SUPPORTED_PARSE_ERRORS: {manifest_only:?}"
    );

    let registry_only: Vec<_> = from_registry.difference(&from_manifest).collect();
    assert!(
        registry_only.is_empty(),
        "Codes in SUPPORTED_PARSE_ERRORS missing from MANIFEST.md under ## Parse errors: {registry_only:?}"
    );
}

/// `(source, [(code, line, column)])` — every code the parser can report, with an input that
/// produces exactly that list and still builds a tree.
type Probe = (&'static str, &'static [(ParseErrorCode, usize, usize)]);

const PARSE_ERROR_PROBES: &[Probe] = &[
    (
        "<div a\"b=1>x</div>",
        &[
            (ParseErrorCode::UnexpectedCharacterInAttributeName, 1, 7),
            (ParseErrorCode::InvalidAttributeName, 1, 6),
        ],
    ),
    (
        "<div =a>x</div>",
        &[
            (
                ParseErrorCode::UnexpectedEqualsSignBeforeAttributeName,
                1,
                6,
            ),
            (ParseErrorCode::InvalidAttributeName, 1, 6),
        ],
    ),
    (
        "<div id=a id=b></div>",
        &[(ParseErrorCode::DuplicateAttribute, 1, 11)],
    ),
    (
        "<div id=></div>",
        &[(ParseErrorCode::MissingAttributeValue, 1, 9)],
    ),
    (
        "<div a=\"1\"b=\"2\"></div>",
        &[(ParseErrorCode::MissingWhitespaceBetweenAttributes, 1, 11)],
    ),
    (
        "<div / a></div>",
        &[(ParseErrorCode::UnexpectedSolidusInTag, 1, 8)],
    ),
    (
        "<div></div x=\"1\">",
        &[(ParseErrorCode::EndTagWithAttributes, 1, 6)],
    ),
    (
        "<p>a</p><div class=\"x",
        &[(ParseErrorCode::EofInTag, 1, 22)],
    ),
    ("<p>a</></p>", &[(ParseErrorCode::MissingEndTagName, 1, 7)]),
    ("<p>a<", &[(ParseErrorCode::EofBeforeTagName, 1, 6)]),
    (
        "<p>1 < 2</p>",
        &[(ParseErrorCode::InvalidFirstCharacterOfTagName, 1, 7)],
    ),
    (
        "<?xml version=\"1.0\"?><p>x</p>",
        &[(ParseErrorCode::UnexpectedQuestionMarkInsteadOfTagName, 1, 2)],
    ),
    (
        "<p>&bogus;</p>",
        &[(ParseErrorCode::UnknownNamedCharacterReference, 1, 4)],
    ),
    (
        "<p>&#;</p>",
        &[(
            ParseErrorCode::AbsenceOfDigitsInNumericCharacterReference,
            1,
            4,
        )],
    ),
    (
        "<p>&#0;</p>",
        &[(ParseErrorCode::NullCharacterReference, 1, 4)],
    ),
    (
        "<p>&#x110000;</p>",
        &[(ParseErrorCode::CharacterReferenceOutsideUnicodeRange, 1, 4)],
    ),
    (
        "<p>&#xD800;</p>",
        &[(ParseErrorCode::SurrogateCharacterReference, 1, 4)],
    ),
    (
        "<p>&copy</p>",
        &[(
            ParseErrorCode::MissingSemicolonAfterCharacterReference,
            1,
            4,
        )],
    ),
    (
        "<p>&#128;</p>",
        &[(ParseErrorCode::ControlCharacterReference, 1, 4)],
    ),
    (
        "<p>&#xFDD0;</p>",
        &[(ParseErrorCode::NoncharacterCharacterReference, 1, 4)],
    ),
    (
        "<div a=x=y></div>",
        &[(
            ParseErrorCode::UnexpectedCharacterInUnquotedAttributeValue,
            1,
            9,
        )],
    ),
    (
        "<p>a\0b</p>",
        &[(ParseErrorCode::UnexpectedNullCharacter, 1, 5)],
    ),
    (
        "<p>a\u{1}b</p>",
        &[(ParseErrorCode::ControlCharacterInInputStream, 1, 5)],
    ),
    (
        "<!--><p>x</p>",
        &[(ParseErrorCode::AbruptClosingOfEmptyComment, 1, 1)],
    ),
    (
        "<!x><p>y</p>",
        &[(ParseErrorCode::IncorrectlyOpenedComment, 1, 1)],
    ),
    (
        "<p>a</p><!-- open",
        &[(ParseErrorCode::EofInComment, 1, 18)],
    ),
    ("<!DOCTYPE html", &[(ParseErrorCode::EofInDoctype, 1, 15)]),
    (
        "<!DOCTYPE><p>x</p>",
        &[
            (ParseErrorCode::MissingDoctypeName, 1, 1),
            (ParseErrorCode::QuirksModeDoctype, 1, 1),
        ],
    ),
    (
        "<p>a</p><my_widget>b</my_widget>",
        &[
            (ParseErrorCode::InvalidTagName, 1, 9),
            (ParseErrorCode::InvalidTagName, 1, 21),
        ],
    ),
    ("<p>a</p></div>", &[(ParseErrorCode::StrayEndTag, 1, 9)]),
    (
        "<div><span>x</div>",
        &[(ParseErrorCode::EndTagDoesNotMatchCurrentNode, 1, 13)],
    ),
    (
        "<p><span>a<div>b</div>",
        &[(ParseErrorCode::ElementClosedImplicitly, 1, 11)],
    ),
    (
        "<html><body><html lang=\"en\"><p>x</p>",
        &[(ParseErrorCode::UnexpectedHtmlStartTag, 1, 13)],
    ),
    (
        "<body class=\"a\"><body id=\"b\"><p>x</p>",
        &[(ParseErrorCode::UnexpectedBodyStartTag, 1, 17)],
    ),
    (
        "<head></head><head>",
        &[(ParseErrorCode::UnexpectedHeadStartTag, 1, 14)],
    ),
    (
        "<!DOCTYPE foo><p>x</p>",
        &[(ParseErrorCode::QuirksModeDoctype, 1, 1)],
    ),
];

/// Each diagnostic's code, line and column, in report order.
type Reported = Vec<(ParseErrorCode, usize, usize)>;

/// Probes for the per-tag limits, whose inputs are too long to spell out.
fn limit_probes() -> Vec<(String, Reported)> {
    let long_name = "a".repeat(MAX_TAG_NAME_BYTES + 1);
    let long_attribute = "a".repeat(MAX_ATTRIBUTE_NAME_BYTES + 1);
    let long_value = "v".repeat(MAX_ATTRIBUTE_VALUE_BYTES + 1);
    let mut full_tag = String::from("<div");
    for index in 0..MAX_ATTRIBUTES_PER_TAG {
        write!(full_tag, " a{index}").expect("writing to a String");
    }
    let past_the_count = full_tag.len().saturating_add(2);
    full_tag.push_str(" extra>");
    vec![
        (
            format!("<{long_name}>x"),
            vec![(ParseErrorCode::TagNameTooLong, 1, 1)],
        ),
        (
            format!("<div {long_attribute}=1>"),
            vec![(ParseErrorCode::AttributeNameTooLong, 1, 6)],
        ),
        (
            format!("<div a=\"{long_value}\">"),
            vec![(ParseErrorCode::AttributeValueTooLong, 1, 6)],
        ),
        (
            full_tag,
            vec![(ParseErrorCode::TooManyAttributes, 1, past_the_count)],
        ),
    ]
}

fn errors_of(source: &str) -> Reported {
    events_of(source)
        .iter()
        .filter_map(|event| match event {
            MockEvent::ParseError { code, location } => {
                Some((*code, location.line(), location.column()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn every_parse_error_code_has_an_exact_probe() {
    let spelled = PARSE_ERROR_PROBES
        .iter()
        .map(|(source, expected)| ((*source).to_owned(), expected.to_vec()));
    let mut probed = BTreeSet::new();
    for (source, expected) in spelled.chain(limit_probes()) {
        let excerpt: String = source.chars().take(60).collect();
        assert_eq!(errors_of(&source), expected, "diagnostics for {excerpt:?}");
        probed.extend(expected.iter().map(|(code, _, _)| code.as_str()));
    }

    let missing: Vec<_> = SUPPORTED_PARSE_ERRORS
        .iter()
        .filter(|code| !probed.contains(*code))
        .collect();
    assert!(missing.is_empty(), "codes without a probe: {missing:?}");
}
