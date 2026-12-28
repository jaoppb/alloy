//! `white-space: pre-wrap` and `pre-line`: hanging spaces and tab stops
//! (CSS Text L3 §4, issue #56).

#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod support;

use support::{ADVANCE, Laid, px, wrapped};

/// The left edge of every glyph, run by run.
fn glyphs(laid: &Laid) -> Vec<i32> {
    laid.fragments()
        .iter()
        .flat_map(|found| {
            let left = found.content().min_x().raw();
            found
                .text()
                .unwrap()
                .runs()
                .flat_map(|run| run.glyphs().iter())
                .map(move |glyph| left + glyph.position().horizontal().raw())
        })
        .collect()
}

#[test]
fn pre_wrap_keeps_spaces_and_newlines_and_wraps() {
    let lines = wrapped("40px", "white-space:pre-wrap", "a  b cccc\nd");

    assert_eq!(lines, ["a  b ", "cccc", "d"]);
}

#[test]
fn spaces_at_a_line_end_hang_under_every_alignment() {
    let laid = |align: &str| {
        let style = format!("width:100px;white-space:pre-wrap;text-align:{align}");
        Laid::new(&format!("<div style='{style}'>ab     \ncd</div>"))
    };
    for (align, free) in [
        ("left", 0),
        ("right", px(100) - 2 * ADVANCE),
        ("center", (px(100) - 2 * ADVANCE) / 2),
    ] {
        // The five spaces draw nothing, so only the letters have glyphs.
        let first: Vec<i32> = glyphs(&laid(align)).into_iter().take(2).collect();
        assert_eq!(first, [free, free + ADVANCE], "{align}");
    }
}

#[test]
fn hanging_spaces_cause_no_wrap_and_add_nothing_to_min_content() {
    assert_eq!(
        wrapped("20px", "white-space:pre-wrap", "ab     cd"),
        ["ab     ", "cd"]
    );
    let body = "<div style='width:0'><div id=item style='display:inline-block;white-space:pre-wrap'>ab     </div></div>";

    assert_eq!(Laid::new(body).width_of("item"), 2 * ADVANCE);
}

#[test]
fn a_tab_runs_to_the_next_stop_of_eight_spaces() {
    for white_space in ["pre", "pre-wrap"] {
        let style = format!("white-space:{white_space}");
        let laid = Laid::new(&format!("<div style='{style}'>a\tb\n\t\tc</div>"));

        assert_eq!(
            glyphs(&laid),
            [0, 8 * ADVANCE, 16 * ADVANCE],
            "{white_space}"
        );
    }
}

#[test]
fn a_tab_stop_counts_letter_spacing() {
    let laid = Laid::new("<div style='white-space:pre;letter-spacing:2px'>\tb</div>");

    assert_eq!(glyphs(&laid), [8 * (ADVANCE + px(2)) + px(1)]);
}

#[test]
fn pre_line_collapses_spaces_and_keeps_newlines() {
    let lines = wrapped("800px", "white-space:pre-line", "  a   b  \n  c\t d\n\ne");

    assert_eq!(lines, ["a b", "c d", "", "e"]);
}

#[test]
fn a_textarea_and_pre_wrap_keep_their_white_space_and_wrap() {
    for body in [
        "<textarea>a  b</textarea>",
        "<pre wrap style='margin:0'>a  b</pre>",
    ] {
        assert_eq!(Laid::new(body).lines(), ["a  b"], "{body}");
    }
}

#[test]
fn justify_widens_nothing_before_the_last_tab_of_a_line() {
    let style = "width:200px;white-space:pre-wrap;text-align:justify";
    let laid = Laid::new(&format!(
        "<div style='{style}'>a b\tcc d eeeeeeeeeeeee</div>"
    ));
    let first: Vec<i32> = glyphs(&laid).into_iter().take(5).collect();

    // `b` keeps its place before the tab stop, and `d` ends the line.
    let end = px(200) - ADVANCE;
    assert_eq!(first, [0, 2 * ADVANCE, 8 * ADVANCE, 9 * ADVANCE, end]);
}
