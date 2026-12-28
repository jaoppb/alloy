//! `text-overflow: ellipsis` (CSS Overflow L3 §4, issue #57). `monospace`
//! advances every glyph 9.6px at 16px, the ellipsis included.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::arithmetic_side_effects)]

mod support;

use css::{
    BlockLayout, CascadeResolver, ComputedText, CssError, LayoutEngine, ShapedGlyph, ShapedRun,
    ShapedText, TextMeasurer, TextRun, UaCascade, ViewportConstraints, collect_style_sheets,
    snapshot,
};
use graphics::{Au, DecorationMetrics, FaceMetrics, FontId, FontSize, GlyphId};
use support::{ADVANCE, LINE, Laid, px};

/// A clipping box `characters` glyphs wide holding `body`.
fn narrow(characters: i32, style: &str, body: &str) -> Laid {
    let width = f64::from(characters * ADVANCE + 1) / 64.0;
    Laid::new(&format!(
        "<div id=box style='width:{width}px; overflow:hidden; text-overflow:ellipsis; {style}'>{body}</div>"
    ))
}

fn rect_of(laid: &Laid, id: &str) -> (i32, i32, i32) {
    let found = laid.first_box(id);
    let content = found.content();
    (
        content.min_x().raw(),
        content.min_y().raw(),
        content.size().width().raw(),
    )
}

#[test]
fn an_unwrapped_line_too_wide_ends_in_an_ellipsis_inside_the_content_edge() {
    let laid = narrow(6, "white-space:nowrap", "abcdefghij");

    assert_eq!(laid.lines(), ["abcde…"]);
    assert!(
        laid.fragments()
            .iter()
            .all(|found| { found.content().max_x().raw() <= 6 * ADVANCE })
    );
}

#[test]
fn the_box_keeps_its_size_and_the_ellipsis_is_its_own_fragment() {
    let laid = narrow(6, "white-space:nowrap", "abcdefghij");
    let node = laid.first_box("box").node();

    assert_eq!(laid.width_of("box"), 6 * ADVANCE + 1);
    assert_eq!(laid.first_box("box").content().size().height().raw(), LINE);
    let own: Vec<_> = laid
        .boxes
        .fragments_of(node)
        .filter_map(|found| found.text())
        .map(|text| text.as_str().to_owned())
        .collect();
    assert_eq!(own, ["…"]);
}

#[test]
fn a_line_that_fits_exactly_has_none() {
    let laid = narrow(6, "white-space:nowrap", "abcdef");

    assert_eq!(laid.lines(), ["abcdef"]);
}

#[test]
fn a_long_word_of_wrapped_text_gets_it_on_its_line_only() {
    let laid = narrow(6, "", "ab cdefghijkl mn");

    assert_eq!(laid.lines(), ["ab", "cdefg…", "mn"]);
}

#[test]
fn a_box_that_clips_nothing_sideways_has_none() {
    for style in ["overflow:visible", "overflow-x:visible; overflow-y:visible"] {
        let laid = narrow(6, &format!("white-space:nowrap; {style}"), "abcdefghij");

        assert_eq!(laid.lines(), ["abcdefghij"], "{style}");
    }
}

#[test]
fn the_body_that_gives_its_overflow_to_the_viewport_has_none() {
    let laid = Laid::new(
        "<style>body { width: 40px; overflow: hidden; text-overflow: ellipsis; \
         white-space: nowrap }</style><body>abcdefghij",
    );

    assert_eq!(laid.lines(), ["abcdefghij"]);
}

#[test]
fn the_first_cluster_stays_in_a_box_narrower_than_the_ellipsis() {
    let laid = narrow(0, "white-space:nowrap", "e\u{301}fg");

    assert_eq!(laid.lines(), ["e\u{301}…"]);
}

#[test]
fn an_atomic_inline_is_removed_whole_and_keeps_an_empty_box_where_it_was() {
    let laid = narrow(
        6,
        "white-space:nowrap",
        "abc<span id=atom style='display:inline-block; width:100px'><b id=inner>x</b></span>",
    );

    assert_eq!(laid.lines(), ["abc…"]);
    assert_eq!(rect_of(&laid, "atom"), (3 * ADVANCE, 0, 0));
    assert_eq!(rect_of(&laid, "inner"), (3 * ADVANCE, 0, 0));
}

#[test]
fn an_atomic_inline_that_starts_the_line_stays() {
    let laid = narrow(
        2,
        "white-space:nowrap",
        "<span id=atom style='display:inline-block; width:100px'></span>abc",
    );

    assert_eq!(laid.width_of("atom"), px(100));
    assert_eq!(laid.lines(), ["…"]);
}

#[test]
fn removed_elements_and_anchors_keep_their_position() {
    let laid = narrow(
        4,
        "white-space:nowrap",
        "abcdef<a id=anchor></a><span id=gone>ghij</span>",
    );

    assert_eq!(laid.lines(), ["abc…"]);
    assert_eq!(rect_of(&laid, "anchor"), (6 * ADVANCE, 0, 0));
    assert_eq!(rect_of(&laid, "gone"), (6 * ADVANCE, 0, 0));
}

#[test]
fn a_cut_inline_box_shrinks_to_what_is_left() {
    let laid = narrow(6, "white-space:nowrap", "ab<a id=link>cdefgh</a>");

    assert_eq!(rect_of(&laid, "link"), (2 * ADVANCE, 0, 3 * ADVANCE));
}

#[test]
fn letter_spacing_counts_for_the_text_and_the_ellipsis() {
    // Six glyphs of 9.6px fit; spaced 9.6px apart, three do.
    let spacing = f64::from(ADVANCE) / 64.0;
    let style = format!("white-space:nowrap; letter-spacing:{spacing}px");
    let laid = narrow(6, &style, "abcdefghij");

    assert_eq!(laid.lines(), ["ab…"]);
}

#[test]
fn a_right_aligned_or_justified_line_that_is_cut_starts_at_the_left() {
    for align in ["right", "center", "justify"] {
        let style = format!("white-space:nowrap; text-align:{align}");
        let laid = narrow(6, &style, "ab cdefghij");

        assert_eq!(laid.lines(), ["ab cd…"], "{align}");
        let lefts = laid
            .fragments()
            .into_iter()
            .map(|found| found.content().min_x());
        assert_eq!(lefts.min(), Some(Au::ZERO), "{align}");
    }
}

#[test]
fn white_space_past_the_edge_is_not_an_overflow() {
    let laid = narrow(3, "white-space:pre-wrap", "abc   ");

    assert_eq!(laid.lines(), ["abc   "]);
}

#[test]
fn the_ellipsis_replaces_the_hyphen_of_a_soft_hyphen() {
    let laid = narrow(4, "", "abcd\u{ad}ef");

    assert_eq!(laid.lines(), ["abc…", "ef"]);
}

#[test]
fn the_anonymous_text_of_a_flex_container_has_none() {
    let laid = narrow(6, "display:flex; white-space:nowrap", "abcdefghij");

    assert_eq!(laid.lines(), ["abcdefghij"]);
}

#[test]
fn an_ellipsis_leaves_the_min_content_width_alone() {
    let laid = Laid::new(
        "<div style='display:flex; width:30px'><div id=item style='overflow:visible; \
         white-space:nowrap; text-overflow:ellipsis'>abcdefghij</div></div>",
    );

    assert_eq!(laid.width_of("item"), 10 * ADVANCE);
}

#[test]
fn a_list_item_keeps_its_outside_marker() {
    let laid = narrow(
        4,
        "white-space:nowrap; display:list-item; list-style:decimal outside",
        "abcdefgh",
    );

    assert!(laid.lines().join("").contains("1. "));
    assert!(laid.lines().join("").contains("abc…"));
}

#[test]
fn each_line_of_preformatted_text_is_cut_by_itself() {
    let laid = narrow(4, "white-space:pre", "abcdefgh\nij\nklmnopqr");

    assert_eq!(laid.lines(), ["abc…", "ij", "klm…"]);
}

/// A measurer whose one face lacks `…`.
struct NoEllipsisGlyph;

impl TextMeasurer for NoEllipsisGlyph {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        let size = FontSize::new(style.font_size());
        let glyphs = run.as_str().char_indices().map(|(at, character)| {
            let glyph = if character == '…' {
                GlyphId::NOTDEF
            } else {
                GlyphId::new(1)
            };
            ShapedGlyph::new(glyph, Au::from_raw(ADVANCE), at..at + character.len_utf8())
        });
        let metrics = FaceMetrics::new(
            style.font_size(),
            Au::ZERO,
            Au::ZERO,
            DecorationMetrics::new(size, None, None),
        );
        Ok(ShapedText::new(ShapedRun::new(
            FontId::new(1),
            size,
            metrics,
            glyphs,
        )))
    }
}

#[test]
fn three_dots_stand_in_where_no_face_has_the_ellipsis() {
    let markup = "<style>body { margin: 0; width: 60px; overflow-x: visible } \
         div { overflow: hidden; white-space: nowrap; text-overflow: ellipsis }</style>\
         <body><div>abcdefghij";
    let tree = dom::parse(markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let styled = UaCascade::new()
        .resolve(&dom, &collect_style_sheets(&dom))
        .unwrap();
    let viewport = ViewportConstraints::new(
        Au::from_whole_px(800).unwrap(),
        Au::from_whole_px(600).unwrap(),
    );
    let boxes = BlockLayout::new(NoEllipsisGlyph)
        .layout(&styled, &viewport)
        .unwrap();

    let texts: Vec<_> = boxes
        .boxes_in_document_order()
        .filter_map(|found| found.text())
        .map(|text| text.as_str().to_owned())
        .collect();
    assert_eq!(texts, ["...", "abc"]);
}

#[test]
fn an_inline_block_cut_inside_a_removed_one_takes_the_outer_position() {
    let laid = narrow(
        4,
        "white-space:nowrap",
        "abcdef<span id=outer style='display:inline-block; width:40px; overflow:hidden; \
         text-overflow:ellipsis'>x<span id=inner style='display:inline-block; width:90px'>\
         <b id=deep>y</b></span></span>",
    );

    for id in ["outer", "inner", "deep"] {
        assert_eq!(rect_of(&laid, id), (6 * ADVANCE, 0, 0), "{id}");
    }
}

#[test]
fn a_very_long_word_is_cut_without_copying_it_per_cluster() {
    let word = "a".repeat(200_000);
    let laid = narrow(6, "white-space:nowrap", &word);

    assert_eq!(laid.lines(), ["aaaaa…"]);
}
