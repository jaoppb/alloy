//! Text decoration lines (CSS Text Decoration L3 §2, issue #57): which text
//! they cross, where, how thick and in what colour, from cascade to display
//! list. The synthetic font at 20px has 12px advances, a baseline 16px down,
//! 1px lines, an underline 2px under the baseline and a strike-through 6px
//! over it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::arithmetic_side_effects)]

use std::sync::Arc;

use alloy::paint_box_tree;
use css::{
    BlockLayout, CascadeResolver, FontBackedMeasurer, LayoutEngine, UaCascade, ViewportConstraints,
    collect_style_sheets, snapshot,
};
use graphics::{Au, Color, DisplayCommand, DisplayListBuilder, SyntheticFontProvider};

const RED: Color = Color::rgb(255, 0, 0);
const GREEN: Color = Color::rgb(0, 128, 0);
const BLUE: Color = Color::rgb(0, 0, 255);
const LINK: Color = Color::rgb(0, 0, 0xee);
const BLACK: Color = Color::rgb(0, 0, 0);

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

/// A command as the tests compare it: a line by where it is, text by its
/// colour.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Mark {
    /// x, y, width and height in pixels.
    Line(i32, i32, i32, i32, Color),
    Text(Color),
}

const fn pixels(length: Au) -> i32 {
    length.raw() / au(1).raw()
}

fn drawn(body: &str) -> Vec<Mark> {
    let markup = format!(
        "<style>body {{ margin: 0; font-size: 20px; line-height: 20px }}</style><body>{body}</body>"
    );
    let tree = dom::parse(&markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let styled = UaCascade::new()
        .resolve(&dom, &collect_style_sheets(&dom))
        .unwrap();
    let fonts = Arc::new(SyntheticFontProvider::new());
    let boxes = BlockLayout::new(FontBackedMeasurer::new(fonts))
        .layout(&styled, &ViewportConstraints::new(au(400), au(200)))
        .unwrap();
    let mut builder = DisplayListBuilder::new();
    paint_box_tree(&boxes, &styled, &SyntheticFontProvider::new(), &mut builder).unwrap();
    builder
        .build()
        .unwrap()
        .iter()
        .filter_map(|command| match *command {
            DisplayCommand::DrawRect { rect, color, .. } => Some(Mark::Line(
                pixels(rect.min_x()),
                pixels(rect.min_y()),
                pixels(rect.size().width()),
                pixels(rect.size().height()),
                color,
            )),
            DisplayCommand::DrawText { color, .. } => Some(Mark::Text(color)),
            _ => None,
        })
        .collect()
}

fn lines(body: &str) -> Vec<Mark> {
    drawn(body)
        .into_iter()
        .filter(|mark| matches!(mark, Mark::Line(..)))
        .collect()
}

#[test]
fn an_underline_is_under_the_baseline_in_the_text_colour_and_before_the_glyphs() {
    assert_eq!(
        drawn("<div style='text-decoration:underline;color:green'>ab</div>"),
        vec![Mark::Line(0, 18, 24, 1, GREEN), Mark::Text(GREEN)]
    );
}

#[test]
fn an_explicit_colour_is_used_and_current_colour_is_the_declaring_box_s() {
    assert_eq!(
        lines("<div style='text-decoration:underline red'>ab</div>"),
        vec![Mark::Line(0, 18, 24, 1, RED)]
    );
    assert_eq!(
        drawn(
            "<div style='text-decoration:underline;color:green'>\
             <span style='color:blue'>ab</span></div>"
        ),
        vec![Mark::Line(0, 18, 24, 1, GREEN), Mark::Text(BLUE)]
    );
}

#[test]
fn the_longhand_takes_currentcolor() {
    assert_eq!(
        lines(
            "<div style='text-decoration-line:underline;color:green;\
             text-decoration-color:red'><span style='text-decoration:underline;\
             text-decoration-color:currentcolor;color:blue'>ab</span></div>"
        ),
        vec![
            Mark::Line(0, 18, 24, 1, RED),
            Mark::Line(0, 18, 24, 1, BLUE)
        ]
    );
}

#[test]
fn a_link_has_one_line_under_a_larger_bold_word_inside_it() {
    let marks = lines("<a href='x'>a<b style='font-size:40px;line-height:20px'>b</b></a>");
    let [
        Mark::Line(0, first, 12, 1, LINK),
        Mark::Line(12, second, 24, 1, LINK),
    ] = marks[..]
    else {
        panic!("{marks:?}");
    };

    assert_eq!(first, second);
}

#[test]
fn a_descendant_adds_a_line_and_text_decoration_none_removes_none() {
    assert_eq!(
        drawn(
            "<div style='text-decoration:underline'>\
             <span style='text-decoration:line-through red'>ab</span></div>"
        ),
        vec![
            Mark::Line(0, 18, 24, 1, BLACK),
            Mark::Text(BLACK),
            Mark::Line(0, 10, 24, 1, RED),
        ]
    );
    assert_eq!(
        lines("<u><span style='text-decoration:none'>ab</span></u>"),
        vec![Mark::Line(0, 18, 24, 1, BLACK)]
    );
}

#[test]
fn the_outermost_box_is_drawn_first_and_the_overline_sits_on_the_ascent() {
    assert_eq!(
        lines(
            "<div style='padding-top:5px;text-decoration:overline red'>\
             <span style='text-decoration:overline blue'>ab</span></div>"
        ),
        vec![Mark::Line(0, 4, 24, 1, RED), Mark::Line(0, 4, 24, 1, BLUE)]
    );
}

#[test]
fn atomic_and_out_of_flow_descendants_are_not_decorated() {
    for inside in [
        "<span style='display:inline-block'>c</span>",
        "<span style='position:absolute'>c</span>",
        "<span style='position:fixed'>c</span>",
        "<img alt='c'>",
    ] {
        let marks = lines(&format!("<u>ab{inside}</u>"));

        // One line, under `ab` alone; an atomic box may move the baseline.
        assert!(
            matches!(marks[..], [Mark::Line(0, _, 24, 1, BLACK)]),
            "{inside}: {marks:?}"
        );
    }
}

#[test]
fn an_atomic_box_decorates_its_own_text() {
    assert_eq!(
        lines("<span style='display:inline-block;text-decoration:underline'>ab</span>"),
        vec![Mark::Line(0, 18, 24, 1, BLACK)]
    );
}

#[test]
fn a_flex_item_is_blockified_so_its_line_reaches_it() {
    assert_eq!(
        lines(
            "<div style='display:flex;text-decoration:underline'>\
             <span style='display:inline-block'>ab</span></div>"
        ),
        vec![Mark::Line(0, 18, 24, 1, BLACK)]
    );
}

#[test]
fn a_decorated_block_passes_the_line_to_its_paragraphs() {
    assert_eq!(
        lines(
            "<div style='text-decoration:underline'><p style='margin:0'>ab</p>\
             <p style='margin:0'>c</p></div>"
        ),
        vec![
            Mark::Line(0, 18, 24, 1, BLACK),
            Mark::Line(0, 38, 12, 1, BLACK)
        ]
    );
}

#[test]
fn a_wrapped_line_is_decorated_on_each_line() {
    assert_eq!(
        lines("<div style='width:30px'><u>ab cd</u></div>"),
        vec![
            Mark::Line(0, 18, 24, 1, BLACK),
            Mark::Line(0, 38, 24, 1, BLACK)
        ]
    );
}

#[test]
fn a_fragment_of_spaces_is_underlined() {
    let marks = lines("<u><b>a</b> <b>b</b></u>");
    let width: i32 = marks
        .iter()
        .map(|mark| match mark {
            Mark::Line(_, 18, width, 1, _) => *width,
            _ => panic!("{marks:?}"),
        })
        .sum();

    assert_eq!((marks.len(), width), (3, 36));
}

#[test]
fn a_hidden_fragment_has_no_line_and_transparent_text_keeps_it() {
    assert_eq!(
        lines("<u>a<span style='visibility:hidden'>b</span></u>"),
        vec![Mark::Line(0, 18, 12, 1, BLACK)]
    );
    assert_eq!(
        drawn("<div style='color:transparent;text-decoration:underline red'>ab</div>"),
        vec![Mark::Line(0, 18, 24, 1, RED)]
    );
}

#[test]
fn text_of_no_size_has_no_line() {
    assert_eq!(lines("<u style='font-size:0'>ab</u>"), vec![]);
}

#[test]
fn no_more_than_32_boxes_decorate_one_fragment() {
    let open = "<u>".repeat(40);

    assert_eq!(lines(&format!("{open}a")).len(), 32);
}

/// The x and width of every line, in order.
fn across(body: &str) -> Vec<(i32, i32)> {
    lines(body)
        .into_iter()
        .filter_map(|mark| match mark {
            Mark::Line(x, _, width, 1, _) => Some((x, width)),
            _ => None,
        })
        .collect()
}

#[test]
fn an_outside_marker_gets_no_line_from_its_item_or_above() {
    for body in [
        "<ol style='margin:0'><li style='text-decoration:underline'>ab</li></ol>",
        "<ol style='margin:0;text-decoration:underline'><li>ab</li></ol>",
    ] {
        // Only `ab`, at the list's 40px padding.
        assert_eq!(across(body), vec![(40, 24)], "{body}");
    }
}

#[test]
fn an_inside_number_is_text_of_its_item_and_is_underlined() {
    let body = "<ol style='margin:0;list-style-position:inside'>\
                <li style='text-decoration:underline'>ab</li></ol>";

    // "1. " is three 12px characters.
    assert_eq!(across(body), vec![(40, 36), (76, 24)]);
}

#[test]
fn a_shape_marker_is_atomic_so_the_line_starts_at_the_text() {
    let summary = "<details><summary style='text-decoration:underline'>ab</summary></details>";
    // The triangle is rectangles too; the underline comes after it, from
    // where the text starts.
    let underlines: Vec<_> = lines(summary)
        .into_iter()
        .filter(|mark| matches!(mark, Mark::Line(_, 18, _, 1, _)))
        .collect();

    assert!(
        matches!(underlines[..], [Mark::Line(1.., 18, 24, 1, _)]),
        "{underlines:?}"
    );
}

#[test]
fn a_line_broken_at_a_soft_hyphen_is_underlined_with_its_hyphen() {
    let body = "<div style='width:80px;text-decoration:underline'>abcd\u{ad}efgh</div>";

    assert_eq!(across(body), vec![(0, 60), (0, 48)]);
}

#[test]
fn a_word_broken_inside_is_underlined_on_each_line() {
    let body =
        "<div style='width:48px;word-break:break-all;text-decoration:underline'>abcdef</div>";

    assert_eq!(across(body), vec![(0, 48), (0, 24)]);
}
