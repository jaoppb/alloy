//! Where a caret may stand, and what one step, one word or one deletion covers.
//!
//! A character is a grapheme cluster. A word is a run of letters, digits and
//! `_`, as browsers treat an address; punctuation and spaces separate.

use core::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

/// The start of the grapheme before `at`, or 0.
pub(super) fn previous_grapheme(text: &str, at: usize) -> usize {
    text.grapheme_indices(true)
        .map(|(start, _)| start)
        .take_while(|&start| start < at)
        .last()
        .unwrap_or(0)
}

/// The end of the grapheme after `at`, or the end of `text`.
pub(super) fn next_grapheme(text: &str, at: usize) -> usize {
    text.grapheme_indices(true)
        .map(|(start, _)| start)
        .find(|&start| start > at)
        .unwrap_or(text.len())
}

/// Where Backspace at `at` deletes back to: a letter with marks loses the last
/// mark only, anything else its whole grapheme.
pub(super) fn backspace_start(text: &str, at: usize) -> usize {
    let start = previous_grapheme(text, at);
    let cluster = text.get(start..at).unwrap_or_default();
    let letter = cluster.chars().next().is_some_and(char::is_alphabetic);
    let last = cluster.chars().next_back().filter(|_| letter);
    last.map_or(start, |mark| at.saturating_sub(mark.len_utf8()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Punctuation,
}

fn class(grapheme: &str) -> Class {
    match grapheme.chars().next() {
        Some(first) if first.is_alphanumeric() || first == '_' => Class::Word,
        Some(first) if first.is_whitespace() => Class::Space,
        _ => Class::Punctuation,
    }
}

/// The graphemes before `at`, nearest first.
fn backwards(text: &str, at: usize) -> impl Iterator<Item = (usize, Class)> {
    let before = text.get(..at).unwrap_or_default();
    before
        .grapheme_indices(true)
        .rev()
        .map(|(start, grapheme)| (start, class(grapheme)))
}

/// The graphemes from `at` on, each with where it ends.
fn forwards(text: &str, at: usize) -> impl Iterator<Item = (usize, Class)> {
    let after = text.get(at..).unwrap_or_default();
    after.grapheme_indices(true).map(move |(start, grapheme)| {
        let end = at.saturating_add(start).saturating_add(grapheme.len());
        (end, class(grapheme))
    })
}

/// The start of the word before `at`.
pub(super) fn word_left(text: &str, at: usize) -> usize {
    backwards(text, at)
        .skip_while(|&(_, class)| class != Class::Word)
        .take_while(|&(_, class)| class == Class::Word)
        .last()
        .map_or(0, |(start, _)| start)
}

/// The end of the word after `at`.
pub(super) fn word_end(text: &str, at: usize) -> usize {
    forwards(text, at)
        .skip_while(|&(_, class)| class != Class::Word)
        .take_while(|&(_, class)| class == Class::Word)
        .last()
        .map_or(text.len(), |(end, _)| end)
}

/// The start of the word after the one at `at`, as Windows moves.
pub(super) fn next_word(text: &str, at: usize) -> usize {
    let after = forwards(text, at)
        .skip_while(|&(_, class)| class == Class::Word)
        .skip_while(|&(_, class)| class != Class::Word)
        .map(|(end, _)| end)
        .next();
    after.map_or(text.len(), |end| previous_grapheme(text, end))
}

/// The run of one class around the grapheme at `at`, or before it at the end.
pub(super) fn word_at(text: &str, at: usize) -> Range<usize> {
    let inside = if at >= text.len() {
        previous_grapheme(text, text.len())
    } else {
        at
    };
    let Some((_, wanted)) = forwards(text, inside).next() else {
        return 0..0;
    };
    let start = backwards(text, inside)
        .take_while(|&(_, class)| class == wanted)
        .last()
        .map_or(inside, |(start, _)| start);
    let end = forwards(text, inside)
        .take_while(|&(_, class)| class == wanted)
        .last()
        .map_or(inside, |(end, _)| end);
    start..end
}

#[cfg(test)]
mod tests {
    use super::{
        backspace_start, next_grapheme, next_word, previous_grapheme, word_at, word_end, word_left,
    };

    const ADDRESS: &str = "http://example.com/my_page?q=1";

    fn part(range: core::ops::Range<usize>) -> &'static str {
        ADDRESS.get(range).unwrap_or_default()
    }

    #[test]
    fn a_step_covers_a_whole_grapheme() {
        let family = "a👨‍👩‍👧b";

        assert_eq!(next_grapheme(family, 1), family.len() - 1);
        assert_eq!(previous_grapheme(family, family.len() - 1), 1);
    }

    #[test]
    fn backspace_takes_the_last_mark_of_a_letter_and_the_whole_of_anything_else() {
        let accented = "e\u{301}";
        let flag = "🇧🇷";

        assert_eq!(backspace_start(accented, accented.len()), 1);
        assert_eq!(backspace_start(flag, flag.len()), 0);
    }

    #[test]
    fn punctuation_separates_words_and_an_underscore_does_not() {
        assert_eq!(word_end(ADDRESS, 0), 4);
        assert_eq!(word_end(ADDRESS, 4), 14);
        assert_eq!(word_left(ADDRESS, ADDRESS.len()), 29);
        assert_eq!(part(word_left(ADDRESS, 26)..26), "my_page");
        assert_eq!(next_word(ADDRESS, 0), 7);
    }

    #[test]
    fn a_word_is_found_from_inside_it_and_from_the_end() {
        assert_eq!(part(word_at(ADDRESS, 9)), "example");
        assert_eq!(part(word_at(ADDRESS, 4)), "://");
        assert_eq!(part(word_at(ADDRESS, ADDRESS.len())), "1");
        assert_eq!(word_at("", 0), 0..0);
    }
}
