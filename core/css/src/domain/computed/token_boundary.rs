//! Keeping two pieces of CSS text apart when they are written side by side.
//!
//! A value is rebuilt as text, from the tokens of a declaration and from the
//! substitution of its `var()` calls. Substitution works on tokens and never
//! makes a new one out of two (CSS Variables L1 §3), so a comment goes between
//! two pieces that would otherwise read back as other tokens: the pairs of the
//! serialization table of CSS Syntax L3 §9. A comment produces no token, so
//! writing one where it is not needed changes nothing.

use crate::domain::identifier::{is_identifier_char, is_identifier_start};

/// What to write between `left` and `right`: an empty comment when the last
/// token of one would merge with the first of the other, else nothing.
pub fn separator_between(left: &str, right: &str) -> &'static str {
    if merges(left, right) { "/**/" } else { "" }
}

fn merges(left: &str, right: &str) -> bool {
    let mut tail = left.chars().rev();
    let mut head = right.chars();
    let (Some(last), Some(first)) = (tail.next(), head.next()) else {
        return false;
    };
    let second_is_digit = head.next().is_some_and(|second| second.is_ascii_digit());
    match (last, first) {
        // `#name` is a hash, `@name` an at-keyword.
        ('#', _) => continues_name(first),
        ('@', _) => is_identifier_start(first) || matches!(first, '-' | '\\'),
        // `+5`, `.5`, `+.5` and `-.5` are numbers.
        ('.', _) => first.is_ascii_digit(),
        ('+', _) => first.is_ascii_digit() || (first == '.' && second_is_digit),
        ('-', '.') => second_is_digit,
        ('/', '*') => true,
        // `1e` and `+5` are the number `1e+5`.
        ('e' | 'E', '+') => tail.next().is_some_and(|digit| digit.is_ascii_digit()),
        // `10%` is a percentage and `10.5` one number.
        (_, '%') => last.is_ascii_digit(),
        (_, '.') => last.is_ascii_digit() && second_is_digit,
        // One name or dimension, or with `(` a function.
        _ => ends_in_name(left, last) && (continues_name(first) || first == '('),
    }
}

/// Whether `left`, ending in `last`, ends inside a name: in a name character,
/// or in an escaped one, which a name keeps whatever it is (`a\!`).
fn ends_in_name(left: &str, last: char) -> bool {
    is_identifier_char(last) || is_escaped_last(left)
}

/// Whether an odd number of backslashes stands before the last character.
fn is_escaped_last(left: &str) -> bool {
    let mut before = left.chars().rev().skip(1);
    before
        .by_ref()
        .take_while(|&character| character == '\\')
        .count()
        % 2
        == 1
}

fn continues_name(character: char) -> bool {
    is_identifier_char(character) || character == '\\'
}
