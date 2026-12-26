#![allow(clippy::unwrap_used)]

use window::InputText;

use super::PastedText;

fn inserted(text: &str) -> PastedText {
    PastedText::Insert(InputText::new(text).unwrap())
}

#[test]
fn line_breaks_and_tabs_are_removed_and_the_lines_joined() {
    let wrapped = "https://example.com/a\r\n/b\n\tc\u{2028}d\u{2029}e";

    assert_eq!(
        PastedText::clean(wrapped),
        inserted("https://example.com/a/bcde")
    );
}

#[test]
fn controls_and_bidirectional_characters_are_removed() {
    let hostile =
        "a\u{0}b\u{7f}c\u{85}d\u{061c}e\u{200e}f\u{200f}g\u{202a}h\u{202e}i\u{2066}j\u{2069}k";

    assert_eq!(PastedText::clean(hostile), inserted("abcdefghijk"));
}

#[test]
fn surrounding_spaces_are_trimmed_and_inner_ones_kept() {
    assert_eq!(
        PastedText::clean(" \u{a0} two words \n"),
        inserted("two words")
    );
}

#[test]
fn text_with_nothing_to_insert_is_empty() {
    for nothing in ["", "  ", "\r\n\t", "\u{202e}"] {
        assert_eq!(PastedText::clean(nothing), PastedText::Empty, "{nothing:?}");
    }
}

#[test]
fn the_limit_is_measured_after_cleaning_and_never_truncates() {
    let longest = "a".repeat(PastedText::MAX_BYTES);

    assert_eq!(
        PastedText::clean(&format!("  {longest}\n")),
        inserted(&longest)
    );
    assert_eq!(
        PastedText::clean(&format!("{longest}b")),
        PastedText::TooLong
    );
}
