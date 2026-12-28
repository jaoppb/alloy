//! Where lines break (CSS Text L3 §5, issue #56): the Unicode algorithm over
//! the text of a whole inline run, `word-break`, `overflow-wrap` and grapheme
//! clusters.

#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod support;

use std::time::{Duration, Instant};

use support::{ADVANCE, Laid, wrapped};

/// Narrower than any letter, so a line breaks wherever it may.
const NARROW: &str = "1px";

#[test]
fn a_line_breaks_at_the_unicode_opportunities_of_the_whole_run() {
    for (text, expected) in [
        ("aa bb", vec!["aa", "bb"]),
        ("well-known", vec!["well-", "known"]),
        ("foo<b>bar</b>", vec!["foobar"]),
        ("aa\u{a0}bb", vec!["aa\u{a0}bb"]),
        ("aa\u{a0}<b>bb</b>", vec!["aa\u{a0}bb"]),
        ("<b>aa</b>\u{a0}bb", vec!["aa\u{a0}bb"]),
        ("aa !", vec!["aa !"]),
        ("中文字", vec!["中", "文", "字"]),
        ("中文」字", vec!["中", "文」", "字"]),
        ("aa\u{3000}bb", vec!["aa\u{3000}", "bb"]),
    ] {
        assert_eq!(wrapped(NARROW, "", text), expected, "{text}");
    }
}

#[test]
fn a_line_breaks_before_and_after_an_inline_block() {
    let laid = Laid::new(
        "<div style='width:1px'>aa<span style='display:inline-block;width:5px'></span>bb</div>",
    );
    let tops: Vec<i32> = laid
        .fragments()
        .iter()
        .map(|found| found.content().min_y().raw())
        .collect();

    assert_eq!(laid.lines(), ["aa", "bb"]);
    assert!(tops[1] > tops[0]);
}

#[test]
fn keep_all_keeps_chinese_text_together() {
    assert_eq!(
        wrapped(NARROW, "word-break:keep-all", "中文字 中"),
        ["中文字", "中"]
    );
}

#[test]
fn break_all_breaks_between_letters_and_keeps_punctuation_rules() {
    assert_eq!(
        wrapped("40px", "word-break:break-all", "abcdefgh"),
        ["abcd", "efgh"]
    );
    assert_eq!(
        wrapped(NARROW, "word-break:break-all", "ab)c"),
        ["a", "b)c"]
    );
}

#[test]
fn the_space_before_a_nowrap_word_decides_whether_it_moves_down() {
    let lines = wrapped(
        "60px",
        "",
        "aaaa <span style='white-space:nowrap'>bbbb</span>cc dd",
    );

    assert_eq!(lines, ["aaaa", "bbbbcc", "dd"]);
}

#[test]
fn a_nowrap_space_offers_no_break() {
    let lines = wrapped(
        NARROW,
        "",
        "<span style='white-space:nowrap'>aa bb</span> cc",
    );

    assert_eq!(lines, ["aa bb", "cc"]);
}

#[test]
fn overflow_wrap_splits_a_word_only_when_it_fits_no_line() {
    for style in [
        "overflow-wrap:break-word",
        "overflow-wrap:anywhere",
        "word-break:break-word",
    ] {
        assert_eq!(
            wrapped("40px", style, "aa bbbbbb"),
            ["aa", "bbbb", "bb"],
            "{style}"
        );
    }
    assert_eq!(wrapped("40px", "", "aa bbbbbb"), ["aa", "bbbbbb"]);
}

#[test]
fn min_content_counts_every_break_but_break_word() {
    let widest = |id_style: &str, outer: &str| {
        let body = format!(
            "<div style='width:0;{outer}'><div id=item style='{id_style}'>ab abcd</div></div>"
        );
        Laid::new(&body).width_of("item")
    };
    for (style, letters) in [
        ("", 4),
        ("overflow-wrap:break-word", 4),
        ("overflow-wrap:anywhere", 1),
        ("word-break:break-all", 1),
    ] {
        let shrunk = widest(&format!("display:inline-block;{style}"), "");
        let flexed = widest(style, "display:flex");
        assert_eq!(shrunk, letters * ADVANCE, "{style}");
        assert_eq!(flexed, letters * ADVANCE, "flex {style}");
    }
}

#[test]
fn a_cluster_is_never_split() {
    let family = "👨\u{200d}👩\u{200d}👧";
    let text = format!("{family}e\u{301}<b>x</b>\u{301}");
    for style in ["word-break:break-all", "overflow-wrap:anywhere"] {
        assert_eq!(
            wrapped(NARROW, style, &text),
            [family, "e\u{301}", "x\u{301}"],
            "{style}"
        );
    }
}

#[test]
fn letter_spacing_is_added_once_to_each_grapheme_cluster() {
    // A Devanagari consonant with a vowel sign is one cluster of two
    // characters.
    let width = |style: &str| Laid::new(&format!("<div style='{style}'>कि</div>"));
    let plain = width("").fragments()[0].content().size().width().raw();
    let spaced = width("letter-spacing:10px").fragments()[0]
        .content()
        .size()
        .width()
        .raw();

    assert_eq!(spaced - plain, 10 * 64);
}

#[test]
fn an_inside_marker_stays_with_the_word_it_is_split_from() {
    let lines = wrapped(
        "40px",
        "overflow-wrap:anywhere",
        "<ol style='list-style-position:inside;margin:0;padding:0'><li>abcdefgh</li></ol>",
    );

    assert_eq!(lines, ["1. a", "bcde", "fgh"]);
}

#[test]
fn a_wbr_offers_a_break_even_where_lines_may_not_wrap() {
    for style in ["", "white-space:nowrap"] {
        assert_eq!(wrapped(NARROW, style, "aa<wbr>bb"), ["aa", "bb"], "{style}");
    }
    assert_eq!(wrapped("800px", "", "aa<wbr>bb"), ["aabb"]);
}

#[test]
fn a_soft_hyphen_shows_only_where_a_line_breaks_at_it() {
    let glyphs = |width: &str| {
        let body = format!("<div style='width:{width}'>aaaa\u{ad}bbbb</div>");
        let laid = Laid::new(&body);
        let widths: Vec<i32> = laid
            .fragments()
            .iter()
            .map(|found| found.content().size().width().raw())
            .collect();
        (laid.lines(), widths)
    };

    assert_eq!(
        glyphs("800px"),
        (vec!["aaaa\u{ad}bbbb".to_string()], vec![8 * ADVANCE])
    );
    let broken = vec!["aaaa\u{ad}".to_string(), "bbbb".to_string()];
    assert_eq!(glyphs("60px"), (broken, vec![5 * ADVANCE, 4 * ADVANCE]));
}

#[test]
fn a_break_at_a_soft_hyphen_leaves_room_for_the_hyphen() {
    // "aaaa bbbb" would fit 9 advances, "aaaa bbbb-" does not.
    let lines = wrapped("87px", "", "aaaa bbbb\u{ad}cccc");

    assert_eq!(lines, ["aaaa", "bbbb\u{ad}cccc"]);
}

#[test]
fn a_soft_hyphen_counts_towards_min_content() {
    let body =
        "<div style='width:0'><div id=item style='display:inline-block'>aaaa\u{ad}bb</div></div>";

    assert_eq!(Laid::new(body).width_of("item"), 5 * ADVANCE);
}

#[test]
fn a_run_that_starts_with_an_element_breaks_by_the_common_ancestors_rules() {
    // The break after the hyphen is between two elements, so their parent's
    // `white-space` rules it, not the first element's.
    let nowrap_first = "<span style='white-space:nowrap'>aaaa-</span><a>bbbb</a>";
    assert_eq!(wrapped("60px", "", nowrap_first), ["aaaa-", "bbbb"]);

    // One level down: `aa` and `cc` meet in the `span`, which may not break.
    let nested = "<span><b style='word-break:break-all'>aa</b>cc</span>";
    assert_eq!(wrapped(NARROW, "", nested), ["a", "acc"]);
}

#[test]
fn a_soft_hyphen_before_or_after_a_tag_still_shows_its_hyphen() {
    for text in [
        "aaaa\u{ad}<b>bbbb</b>",
        "<b>aaaa\u{ad}</b>bbbb",
        "aaaa<b>\u{ad}</b>bbbb",
    ] {
        assert_eq!(line_widths(text), [5 * ADVANCE, 4 * ADVANCE], "{text:?}");
    }
}

#[test]
fn a_line_that_wraps_at_the_space_after_a_soft_hyphen_shows_no_hyphen() {
    for text in [
        "aaaa\u{ad} bbbb",
        "aaaa\u{ad}<b> bbbb</b>",
        "<b>aaaa\u{ad}</b> bbbb",
    ] {
        assert_eq!(line_widths(text), [4 * ADVANCE, 4 * ADVANCE], "{text:?}");
    }
}

/// The width of each line of `text` in a 60px box, its fragments summed.
fn line_widths(text: &str) -> Vec<i32> {
    let laid = Laid::new(&format!("<div style='width:60px'>{text}</div>"));
    let mut lines = std::collections::BTreeMap::new();
    for found in laid.fragments() {
        let width = found.content().size().width().raw();
        *lines.entry(found.content().min_y().raw()).or_insert(0) += width;
    }
    lines.into_values().collect()
}

#[test]
fn a_hyphenated_word_stays_whole_when_the_rest_of_it_is_narrower_than_the_hyphen() {
    // "x aaaa" and the narrowed "b" are 62px; "x aaaa-" would be 67px.
    let lines = wrapped(
        "64px",
        "",
        "x aaaa\u{ad}<span style='letter-spacing:-5px'>b</span>",
    );

    assert_eq!(lines, ["x aaaa\u{ad}b"]);
}

#[test]
fn keep_all_still_takes_the_breaks_of_overflow_wrap() {
    let lines = wrapped(NARROW, "word-break:keep-all;overflow-wrap:anywhere", "中文");

    assert_eq!(lines, ["中", "文"]);
}

#[test]
fn units_of_no_width_ending_in_soft_hyphens_are_laid_out_in_linear_time() {
    // The word spacing cancels each no-break space, so every unit stays on the
    // line and each could look through all the ones after it.
    let text = "\u{a0}\u{ad}".repeat(16_000);
    let body = format!("<div style='width:1px;word-spacing:-9.59375px'>{text}</div>");

    let started = Instant::now();
    Laid::new(&body);

    assert!(started.elapsed() < Duration::from_secs(5));
}
