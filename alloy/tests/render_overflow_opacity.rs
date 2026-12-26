//! `overflow` clipping and `opacity` reach the picture and the link regions
//! (#55).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;

use alloy::{DEFAULT_FONT_SIZE, RenderOptions, render_dom_with_links, render_html_to_png};
use browser::{ImageStore, LinkTarget, LinkTargets};
use css::StyleSheetSet;
use graphics::decode_png;
use graphics::golden::assert_matches_golden;
use graphics::{
    Au, Color, FontId, Framebuffer, Point, Rect, Size, SoftwareCpuBackend, SurfaceSize,
    SyntheticFontProvider,
};

const WHITE: Color = Color::WHITE;
const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);
const PALE_GREEN: Color = Color::rgb(204, 255, 204);
const PALE_GREY: Color = Color::rgb(204, 204, 204);

fn page(style: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><style>body{{margin:0}}{style}</style></head>\
         <body>{body}</body></html>"
    )
}

fn render(style: &str, body: &str) -> Framebuffer {
    let options = RenderOptions::new(200, 60);
    let png = render_html_to_png(&page(style, body), &options).expect("renders");
    decode_png(&png).expect("a valid PNG")
}

fn pixel(frame: &Framebuffer, column: u32, row: u32) -> Color {
    frame.pixel(column, row).expect("inside the frame")
}

/// How many pixels of rows `from..to` are not the white canvas.
fn painted_rows(frame: &Framebuffer, from: u32, to: u32) -> usize {
    (from..to)
        .flat_map(|row| (0..frame.width()).map(move |column| (column, row)))
        .filter(|&(column, row)| pixel(frame, column, row) != WHITE)
        .count()
}

fn holds(frame: &Framebuffer, color: Color) -> bool {
    (0..frame.height())
        .any(|row| (0..frame.width()).any(|column| pixel(frame, column, row) == color))
}

fn golden_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name)
}

const TEXT_BODY: &str = "<div id=a>Hello world text here</div><div id=b>second block</div>";

#[test]
fn overflow_hidden_cuts_the_text_at_the_padding_edge() {
    let style = "#a{height:5px;background:#0f0}#b{margin-top:30px}";
    let visible = render(style, TEXT_BODY);
    let clipped = render(&format!("{style}#a{{overflow:hidden}}"), TEXT_BODY);

    assert!(painted_rows(&visible, 5, 30) > 0);
    assert_eq!(painted_rows(&clipped, 5, 30), 0);
    assert_matches_golden(&clipped, &golden_path("overflow_hidden.png"));
}

#[test]
fn opacity_blends_a_box_and_its_text_as_one_group() {
    let frame = render("#a{opacity:0.2;background:#0f0}", TEXT_BODY);

    assert!(holds(&frame, PALE_GREEN), "the background at 20%");
    assert!(
        holds(&frame, PALE_GREY),
        "the text at 20%, hiding the green"
    );
    assert_matches_golden(&frame, &golden_path("opacity_group.png"));
}

#[test]
fn a_lone_box_fades_once() {
    let frame = render(
        "#a{opacity:0.2;background:#0f0;height:10px}",
        "<div id=a></div>",
    );

    assert_eq!(pixel(&frame, 0, 0), PALE_GREEN);
}

#[test]
fn nested_clips_intersect() {
    let frame = render(
        "#outer{width:40px;height:40px;overflow:hidden}\
         #inner{width:100px;height:10px;overflow:hidden}\
         #child{width:150px;height:50px;background:#f00}",
        "<div id=outer><div id=inner><div id=child></div></div></div>",
    );

    assert_eq!(pixel(&frame, 39, 9), RED);
    assert_eq!(pixel(&frame, 40, 9), WHITE);
    assert_eq!(pixel(&frame, 39, 10), WHITE);
}

#[test]
fn the_clip_is_the_padding_box_and_keeps_the_box_border() {
    let frame = render(
        "#a{width:20px;height:20px;padding:5px;border:5px solid #00f;overflow:hidden}\
         #child{width:100px;height:100px;background:#f00}",
        "<div id=a><div id=child></div></div>",
    );

    assert_eq!(pixel(&frame, 34, 34), RED, "the padding is inside the clip");
    assert_eq!(pixel(&frame, 35, 20), BLUE, "the border is not overdrawn");
    assert_eq!(pixel(&frame, 40, 20), WHITE);
    assert_eq!(pixel(&frame, 20, 40), WHITE);
}

#[test]
fn clip_on_one_axis_leaves_the_other_open() {
    let frame = render(
        "#a{width:20px;height:10px;overflow-x:clip}\
         #child{width:100px;height:30px;background:#f00}",
        "<div id=a><div id=child></div></div>",
    );

    assert_eq!(pixel(&frame, 19, 29), RED);
    assert_eq!(pixel(&frame, 20, 0), WHITE);
}

#[test]
fn a_scrolling_value_on_one_axis_clips_both() {
    let frame = render(
        "#a{width:20px;height:10px;overflow-x:hidden}\
         #child{width:100px;height:30px;background:#f00}",
        "<div id=a><div id=child></div></div>",
    );

    assert_eq!(pixel(&frame, 19, 9), RED);
    assert_eq!(pixel(&frame, 19, 10), WHITE);
}

#[test]
fn the_body_hands_its_overflow_to_the_viewport() {
    let frame = render(
        "body{height:5px;overflow:hidden}#a{height:30px;background:#f00}",
        "<div id=a></div>",
    );

    assert_eq!(pixel(&frame, 0, 29), RED);
}

/// A wrapped `<span>`: a clip would keep only one of its lines.
#[test]
fn an_inline_box_does_not_clip() {
    let body = "<div><span id=a>several words on lines</span></div>";
    let style = "div{width:60px}";

    let plain = render(style, body);
    let styled = render(&format!("{style}#a{{overflow:hidden}}"), body);

    assert_eq!(plain.as_rgba8(), styled.as_rgba8());
}

#[test]
fn an_inline_flex_item_clips() {
    let frame = render(
        "#f{display:flex}#a{width:20px;height:10px;overflow:hidden}\
         #child{width:100px;height:30px;background:#f00}",
        "<div id=f><span id=a><div id=child></div></span></div>",
    );

    assert_eq!(pixel(&frame, 19, 9), RED);
    assert_eq!(pixel(&frame, 19, 10), WHITE);
}

#[test]
fn the_root_hands_its_overflow_to_the_viewport() {
    let frame = render(
        "html{height:5px;overflow:hidden}#a{height:30px;background:#f00}",
        "<div id=a></div>",
    );

    assert_eq!(pixel(&frame, 0, 29), RED);
}

/// The link regions of the page.
fn links(style: &str, body: &str) -> LinkTargets {
    let dom_tree = dom::parse(&page(style, body)).expect("parses").into_tree();
    let fonts = Arc::new(SyntheticFontProvider::new().with_size(FontId::new(1), DEFAULT_FONT_SIZE));
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(&fonts));
    let (_, targets) = render_dom_with_links(
        &dom_tree,
        StyleSheetSet::default(),
        &ImageStore::new(),
        SurfaceSize::new(200, 60).expect("a surface"),
        &fonts,
        &mut backend,
    )
    .expect("renders");
    targets
}

#[test]
fn a_link_clipped_out_of_view_has_no_region() {
    let targets = links(
        "#a{height:5px;overflow:hidden}a{display:block;margin-top:20px}",
        "<div id=a><a href=/hidden>gone</a></div>",
    );

    assert_eq!(targets, LinkTargets::none());
}

#[test]
fn a_partly_clipped_link_is_clickable_only_where_it_shows() {
    let targets = links(
        "#a{height:5px;overflow:hidden}a{display:block}",
        "<div id=a><a href=/cut>cut</a></div>",
    );

    let au = |pixels| Au::from_whole_px(pixels).expect("in range");
    let size = Size::new(au(200), au(5)).expect("positive");
    let shown = LinkTarget::new(Rect::new(Point::ORIGIN, size), "/cut");
    assert!(targets.iter().count() > 0);
    // The box fragment spans the block; the text fragment only its own line.
    assert_eq!(targets.iter().next(), Some(&shown));
}

/// A `<details>` with no `<summary>` gets one the styled tree generates, whose
/// id is past every document node's (#92).
#[test]
fn a_generated_summary_is_clipped_like_any_child() {
    let body = "<details id=a></details>";
    let style = "#a{height:5px}";

    let visible = render(style, body);
    let clipped = render(&format!("{style}#a{{overflow:hidden}}"), body);

    assert!(painted_rows(&visible, 5, 30) > 0);
    assert!(painted_rows(&clipped, 0, 5) > 0);
    assert_eq!(painted_rows(&clipped, 5, 30), 0);
}

#[test]
fn a_generated_summary_clipped_out_of_view_is_not_clickable() {
    let targets = links(
        "a{display:block}#a{height:0;overflow:hidden}",
        "<a href=/hidden><div id=a><details></details></div></a>",
    );

    assert_eq!(targets, LinkTargets::none());
}
