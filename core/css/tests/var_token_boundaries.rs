//! A `var()` substitution never makes one token out of two (CSS Variables L1
//! §3), and changes nothing where nothing would merge.

#![allow(clippy::unwrap_used)]

use css::domain::computed::variables::{
    CustomPropertiesMap, VariableError, VariableName, VariableValue,
};
use css::infrastructure::cascade::variable_values::{MAX_SUBSTITUTED_BYTES, substitute_variables};
use css::infrastructure::parser::token::Token;
use css::infrastructure::parser::tokenize;

/// One of each shape a value can begin or end with.
const PIECES: [&str; 36] = [
    "10",
    "10px",
    "1e",
    "1e+",
    "1.5",
    ".5",
    "+5",
    "-5",
    "10%",
    "5",
    "e5",
    "e+5",
    "red",
    "a",
    "--x",
    "-",
    "+",
    ".",
    "#",
    "@",
    "/",
    "*",
    "%",
    "(",
    ")",
    ",",
    "#fff",
    "@media",
    "\"s\"",
    "'s'",
    "rgb(0,0,0)",
    "url(x)",
    "!",
    ">",
    "[",
    "]",
];

fn map_of(entries: &[(&str, &str)]) -> CustomPropertiesMap {
    let mut map = CustomPropertiesMap::new();
    for (name, value) in entries {
        map.set(VariableName::new(name).unwrap(), VariableValue::new(value));
    }
    map
}

fn tokens(text: &str) -> Vec<Token> {
    tokenize(text)
        .iter()
        .map(|spanned| spanned.token().clone())
        .collect()
}

#[test]
fn every_pair_of_substituted_values_keeps_its_own_tokens() {
    for left in PIECES {
        for right in PIECES {
            let map = map_of(&[("--l", left), ("--r", right)]);
            let joined = substitute_variables("var(--l)var(--r)", &map).unwrap();
            let expected = [tokens(left), tokens(right)].concat();
            assert_eq!(tokens(&joined), expected, "{left} then {right}: {joined}");
        }
    }
}

#[test]
fn a_substituted_value_with_no_neighbour_is_unchanged() {
    for piece in PIECES {
        let map = map_of(&[("--v", piece), ("--empty", "")]);
        for value in ["var(--v)", "var(--empty)var(--v)var(--empty)"] {
            assert_eq!(substitute_variables(value, &map).unwrap(), piece);
        }
    }
}

#[test]
fn values_that_cannot_merge_are_written_side_by_side() {
    let map = map_of(&[("--r", "0"), ("--c", "red"), ("--w", "4px")]);
    for (value, expected) in [
        ("rgb(var(--r),var(--r), 0)", "rgb(0,0, 0)"),
        ("var(--w) var(--c)", "4px red"),
        ("calc(var(--w)*var(--r))", "calc(4px*0)"),
        ("var(--c)/var(--c)", "red/red"),
    ] {
        assert_eq!(substitute_variables(value, &map).unwrap(), expected);
    }
}

#[test]
fn literal_text_and_fallbacks_are_kept_apart_too() {
    let map = map_of(&[("--n", "10"), ("--empty", "")]);
    for (value, expected) in [
        ("var(--n)px", "10/**/px"),
        ("var(--n)%", "10/**/%"),
        ("#var(--n)", "#/**/10"),
        ("var(--n)var(--empty)px", "10/**/px"),
        ("var(--no, a)var(--no, b)", "a/**/b"),
        ("var(--no,var(--n))var(--n)", "10/**/10"),
    ] {
        assert_eq!(substitute_variables(value, &map).unwrap(), expected);
    }
}

/// A name keeps an escaped character whatever it is, so one ending in it still
/// takes what follows.
#[test]
fn a_name_ending_in_an_escaped_character_is_kept_apart() {
    for name in [r"a\!", r"a\\", r"\)"] {
        for right in ["b", "("] {
            let map = map_of(&[("--l", name), ("--r", right)]);
            let joined = substitute_variables("var(--l)var(--r)", &map).unwrap();
            let expected = [tokens(name), tokens(right)].concat();
            assert_eq!(tokens(&joined), expected, "{name} then {right}: {joined}");
        }
    }
}

/// The separators are part of the substituted text, so they cannot be used to
/// pass the budget.
#[test]
fn separators_count_towards_the_substitution_limit() {
    let half = "x".repeat(MAX_SUBSTITUTED_BYTES / 2);
    let map = map_of(&[("--half", &half)]);
    assert_eq!(
        substitute_variables("var(--half)var(--half)", &map),
        Err(VariableError::ExpansionLimit {
            limit_bytes: MAX_SUBSTITUTED_BYTES
        })
    );
}
