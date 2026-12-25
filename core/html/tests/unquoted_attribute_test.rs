//! Unquoted attribute values (WHATWG §13.2.5.36 and §13.2.5.38, issue #472).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use html::{ParseErrorCode, TagToken, Token, Tokenizer};

/// The first start tag of `markup`, and the diagnostics reported before it as `(code, column)`.
fn start_tag(markup: &str) -> (TagToken, Vec<(ParseErrorCode, usize)>) {
    let mut tokenizer = Tokenizer::new(markup);
    let mut errors = Vec::new();
    loop {
        match tokenizer.pump_next_token() {
            Token::StartTag(tag) => return (tag, errors),
            Token::ParseError(error) => errors.push((error.code(), error.location().column())),
            Token::EndOfFile => panic!("no start tag in {markup:?}"),
            _ => {}
        }
    }
}

/// Asserts that `markup` has exactly one attribute, with this value, and is not self-closing.
fn assert_only_value(markup: &str, name: &str, value: &str) {
    let (tag, _) = start_tag(markup);
    assert_eq!(
        tag.attributes().get_value_str(name),
        Some(value),
        "{markup}"
    );
    assert_eq!(tag.attributes().iter().count(), 1, "{markup}");
    assert!(!tag.is_self_closing(), "{markup}");
}

#[test]
fn a_slash_is_part_of_an_unquoted_value() {
    for (markup, name, value) in [
        ("<a href=/foo/bar>", "href", "/foo/bar"),
        ("<a href=http://h.test/a/b>", "href", "http://h.test/a/b"),
        ("<a href=real/>", "href", "real/"),
        ("<img src=img/a.png>", "src", "img/a.png"),
        ("<a href=/>", "href", "/"),
        ("<br class=a/>", "class", "a/"),
    ] {
        assert_only_value(markup, name, value);
        assert_eq!(start_tag(markup).1, [], "{markup}");
    }
}

#[test]
fn a_solidus_after_whitespace_still_self_closes() {
    let (tag, errors) = start_tag("<br class=a />");
    assert_eq!(tag.attributes().get_value_str("class"), Some("a"));
    assert!(tag.is_self_closing());
    assert_eq!(errors, []);
}

#[test]
fn a_reference_starting_an_unquoted_value_is_decoded() {
    assert_only_value("<a href=&amp;x>", "href", "&x");
    assert_only_value("<a href=&#47;a>", "href", "/a");
    assert_only_value("<a href=&>", "href", "&");
}

#[test]
fn a_suspicious_first_character_is_reported_and_kept() {
    for (markup, value) in [
        ("<a href==x>", "=x"),
        ("<a href=<x>", "<x"),
        ("<a href=`x>", "`x"),
    ] {
        assert_only_value(markup, "href", value);
        assert_eq!(
            start_tag(markup).1,
            [(
                ParseErrorCode::UnexpectedCharacterInUnquotedAttributeValue,
                9
            )],
            "{markup}"
        );
    }
}
