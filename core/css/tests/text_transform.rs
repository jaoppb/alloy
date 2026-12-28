//! `text-transform` with its language rules (CSS Text L3 §2.1, issues #56 and
//! #243).

#![allow(clippy::unwrap_used)]

mod support;

use std::borrow::Cow;

use css::domain::computed::text_advance::TextTransform;
use css::{Language, transform_text};
use support::{Laid, wrapped};

fn check(transform: TextTransform, language: &str, table: &[(&str, &str)]) {
    let language = Language::from_attribute(language);
    for (text, expected) in table {
        let shown = transform_text(transform, language, text);
        assert_eq!(shown, *expected, "{transform} {text:?}");
    }
}

#[test]
fn capitalize_raises_the_first_letter_of_each_word() {
    check(
        TextTransform::Capitalize,
        "",
        &[
            ("", ""),
            ("alloy browser engine", "Alloy Browser Engine"),
            ("(alloy", "(Alloy"),
            ("«été»", "«Été»"),
            ("\"quoted\" word—dash", "\"Quoted\" Word—Dash"),
            ("well-known don't", "Well-Known Don't"),
            ("1st ñandú ébène", "1st Ñandú Ébène"),
            ("ǆ ǈ ß ﬁn", "ǅ ǈ Ss Fin"),
            ("alREADY", "AlREADY"),
        ],
    );
}

#[test]
fn uppercase_and_lowercase_use_the_full_mappings() {
    check(TextTransform::Uppercase, "", &[("straße ﬁ", "STRASSE FI")]);
    check(
        TextTransform::Lowercase,
        "",
        &[
            ("ΟΔΟΣ ΟΔΟΣ.", "οδος οδος."),
            ("ΟΔΟΣ'Α Σ", "οδοσ'α σ"),
            ("İ", "i\u{307}"),
        ],
    );
}

#[test]
fn turkish_and_azeri_keep_the_dot() {
    for language in ["tr", "az-Latn"] {
        check(TextTransform::Uppercase, language, &[("ilık", "İLIK")]);
        check(TextTransform::Lowercase, language, &[("IİI\u{307}", "ıii")]);
        check(TextTransform::Capitalize, language, &[("izmir", "İzmir")]);
    }
}

#[test]
fn lithuanian_keeps_the_dot_under_an_accent() {
    check(
        TextTransform::Lowercase,
        "lt",
        &[
            (
                "I\u{300}J\u{301}Ì",
                "i\u{307}\u{300}j\u{307}\u{301}i\u{307}\u{300}",
            ),
            ("IJ", "ij"),
        ],
    );
    check(
        TextTransform::Uppercase,
        "lt",
        &[("i\u{307}\u{301}", "I\u{301}")],
    );
}

#[test]
fn dutch_capitalizes_ij_together() {
    check(
        TextTransform::Capitalize,
        "nl",
        &[("ijsland ik", "IJsland Ik")],
    );
    check(TextTransform::Capitalize, "en", &[("ijsland", "Ijsland")]);
}

#[test]
fn greek_uppercase_drops_accents_and_keeps_the_dialytika() {
    check(
        TextTransform::Uppercase,
        "el",
        &[
            ("άλφα", "ΑΛΦΑ"),
            ("ή εγώ ήρα", "Ή ΕΓΩ ΗΡΑ"),
            ("Μάιος", "ΜΑΪΟΣ"),
            ("προϊόν ΐ", "ΠΡΟΪΟΝ Ϊ"),
            ("ᾳ ἄ", "ΑΙ Α"),
            ("α\u{301} η\u{301}", "Α Ή"),
            // The accent kept these vowels apart from the one before them.
            ("α\u{301}ι α\u{301}υ", "ΑΪ ΑΫ"),
        ],
    );
    check(TextTransform::Uppercase, "", &[("άλφα", "ΆΛΦΑ")]);
}

#[test]
fn none_borrows_the_text() {
    let shown = transform_text(TextTransform::None, None, "as is");

    assert!(matches!(shown, Cow::Borrowed("as is")));
}

#[test]
fn case_rules_see_across_element_boundaries() {
    let lines = wrapped(
        "800px",
        "text-transform:capitalize",
        "al<b>loy</b> <i>bro</i>wser",
    );
    let sigma = wrapped("800px", "text-transform:lowercase", "ΟΔΟ<b>Σ</b> <b>Σ</b>Α");

    assert_eq!(lines, ["Alloy Browser"]);
    assert_eq!(sigma, ["οδος σα"]);
}

#[test]
fn an_inline_block_separates_words() {
    let lines = wrapped(
        "800px",
        "text-transform:capitalize",
        "al<span style='display:inline-block;width:5px'></span>loy",
    );

    assert_eq!(lines, ["AlLoy"]);
}

#[test]
fn each_part_uses_its_own_elements_transform() {
    let lines = wrapped(
        "800px",
        "text-transform:uppercase",
        "a<span style='text-transform:none'>b</span>c",
    );

    assert_eq!(lines, ["AbC"]);
}

#[test]
fn the_language_is_the_nearest_lang_attribute() {
    let body = "<div style='text-transform:uppercase' lang=tr>i<p lang=en>i</p>\
                <p lang=''>i</p><p>i</p></div>";

    assert_eq!(Laid::new(body).lines(), ["İ", "I", "I", "İ"]);
}

#[test]
fn a_transformed_word_is_measured_and_broken_as_shown() {
    let lines = wrapped(
        "60px",
        "text-transform:uppercase;overflow-wrap:anywhere",
        "straße",
    );

    assert_eq!(lines, ["STRASS", "E"]);
}
