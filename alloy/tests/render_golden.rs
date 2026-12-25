//! End-to-end headless render golden tests and determinism gate (ADR-0016).
//!
//! Asserts that:
//! 1. HTML parsed, styled, laid out, and rasterized to PNG matches a blessed
//!    golden image pixel-for-pixel (`UPDATE_GOLDEN=1` supported).
//! 2. 100 consecutive executions produce byte-for-byte identical PNG outputs.
//! 3. Invalid surface dimensions are cleanly refused with `AlloyError::InvalidDimensions`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use alloy::{AlloyError, RenderOptions, render_html_to_png, run_render};
use css::{
    BlockLayout, CascadeResolver, FontBackedMeasurer, LayoutBoxTree, LayoutEngine, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::golden::assert_matches_golden;
use graphics::{Au, Color, SyntheticFontProvider, decode_png};

const TEST_HTML: &str = include_str!("fixtures/test_page.html");

fn golden_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name)
}

#[test]
fn render_pipeline_matches_golden_reference() {
    let options = RenderOptions::new(320, 240);
    let png_bytes = render_html_to_png(TEST_HTML, &options).expect("render succeeds");
    let frame = decode_png(&png_bytes).expect("output must be a valid PNG");
    assert_matches_golden(&frame, &golden_path("pipeline.png"));
}

#[test]
fn render_pipeline_is_strictly_deterministic_over_100_runs() {
    let options = RenderOptions::new(320, 240);
    let reference_bytes = render_html_to_png(TEST_HTML, &options).expect("first render succeeds");

    for iteration in 1..=100 {
        let current_bytes =
            render_html_to_png(TEST_HTML, &options).expect("subsequent render succeeds");
        assert_eq!(
            reference_bytes, current_bytes,
            "render output diverged on iteration {iteration}"
        );
    }
}

#[test]
fn run_render_convenience_matches_render_html_to_png() {
    let options = RenderOptions::new(320, 240);
    let direct_bytes = render_html_to_png(TEST_HTML, &options).expect("direct render succeeds");
    let convenience_bytes = run_render(TEST_HTML, 320, 240).expect("convenience render succeeds");
    assert_eq!(direct_bytes, convenience_bytes);
}

#[test]
fn invalid_surface_dimensions_are_refused() {
    let zero_width = RenderOptions::new(0, 600);
    let result_zero_width = render_html_to_png(TEST_HTML, &zero_width);
    assert!(matches!(
        result_zero_width,
        Err(AlloyError::InvalidDimensions)
    ));

    let zero_height = RenderOptions::new(800, 0);
    let result_zero_height = render_html_to_png(TEST_HTML, &zero_height);
    assert!(matches!(
        result_zero_height,
        Err(AlloyError::InvalidDimensions)
    ));
}

/// `height` sits outside the `@media` block so the body box is 60px tall in
/// both cases; only the `background-color` is media-gated, so the sampled
/// pixel isolates whether the query fired.
fn media_page(query: &str) -> String {
    format!(
        "<html><head><style>body {{ height: 60px }} \
         @media {query} {{ body {{ background-color: #00ff00 }} }}</style></head>\
         <body>hi</body></html>"
    )
}

const GREEN: graphics::Color = graphics::Color::rgb(0x00, 0xFF, 0x00);

#[test]
fn a_supported_media_query_applies_once_the_pipeline_knows_the_viewport() {
    let options = RenderOptions::new(200, 120);

    let fires = render_html_to_png(&media_page("(min-width: 1px)"), &options).expect("render");
    let fired_frame = decode_png(&fires).expect("valid PNG");
    assert_eq!(
        fired_frame.pixel(20, 30),
        Some(GREEN),
        "`@media (min-width: 1px)` must apply at a 200px-wide viewport"
    );

    let skipped = render_html_to_png(&media_page("(min-width: 5000px)"), &options).expect("render");
    let skipped_frame = decode_png(&skipped).expect("valid PNG");
    assert_ne!(
        skipped_frame.pixel(20, 30),
        Some(GREEN),
        "`@media (min-width: 5000px)` must not apply at 200px wide"
    );
}

#[test]
fn rendering_html_with_svg_and_unregistered_images_does_not_crash() {
    let html = "<html><body><svg width=\"24\" height=\"24\"></svg><img src=\"missing.png\"><img alt=\"no src\"></body></html>";
    let options = RenderOptions::new(100, 100);
    let bytes =
        render_html_to_png(html, &options).expect("render succeeds without ImageUnavailable crash");
    assert!(!bytes.is_empty());
}

#[test]
fn inline_svg_renders_byte_identical_to_inline_block_span() {
    let options = RenderOptions::new(100, 100);
    let svg_html = "<!DOCTYPE html><html><body><svg width=\"20\" height=\"20\"><text>hello</text></svg></body></html>";
    let span_html = "<!DOCTYPE html><html><body><span style=\"display:inline-block;width:20px;height:20px\"></span></body></html>";

    let svg_bytes = render_html_to_png(svg_html, &options).expect("svg render succeeds");
    let span_bytes = render_html_to_png(span_html, &options).expect("span render succeeds");

    assert_eq!(
        svg_bytes, span_bytes,
        "<svg width=\"20\" height=\"20\"><text>hello</text></svg> must render byte-identical to inline-block span"
    );
}
const RED: graphics::Color = graphics::Color::rgb(0xFF, 0x00, 0x00);

#[test]
fn border_shorthand_sets_style_and_color_and_paints_correctly() {
    let html = "<!doctype html><html><head><style>body{margin:0;background:#fff} #a{border:4px solid red;color:blue}</style></head>\
                <body><div id=\"a\">Hello world text here</div></body></html>";
    let options = RenderOptions::new(400, 200);
    let bytes = render_html_to_png(html, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    // The top border row (y = 0..4, x = 0..400) must be red (255, 0, 0), not text color blue.
    assert_eq!(
        frame.pixel(10, 2),
        Some(RED),
        "top border pixels must be painted in red, not blue"
    );
}

#[test]
fn border_width_with_no_border_style_renders_same_as_no_border() {
    let with_border_width = "<!doctype html><html><head><style>body{margin:0;background:#fff} #a{border-width:4px;color:blue}</style></head>\
                             <body><div id=\"a\">Hello world text here</div></body></html>";
    let without_border = "<!doctype html><html><head><style>body{margin:0;background:#fff} #a{color:blue}</style></head>\
                          <body><div id=\"a\">Hello world text here</div></body></html>";
    let options = RenderOptions::new(400, 200);
    let bytes_with_width =
        render_html_to_png(with_border_width, &options).expect("render with width succeeds");
    let bytes_without =
        render_html_to_png(without_border, &options).expect("render without border succeeds");

    assert_eq!(
        bytes_with_width, bytes_without,
        "border-width alone with no border-style must render identically to no border"
    );
}

#[test]
fn a_border_bottom_shorthand_draws_a_rule_along_the_bottom_edge_only() {
    let html = "<!doctype html><html><head><style>body{margin:0;background:#fff} #a{width:100px;height:20px;border-bottom:2px solid red}</style></head>\
                <body><div id=\"a\"></div></body></html>";
    let options = RenderOptions::new(120, 40);
    let bytes = render_html_to_png(html, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    let red: Vec<(u32, u32)> = (0..40)
        .flat_map(|y| (0..120).map(move |x| (x, y)))
        .filter(|&(x, y)| frame.pixel(x, y) == Some(RED))
        .collect();
    let expected: Vec<(u32, u32)> = (20..22)
        .flat_map(|y| (0..100).map(move |x| (x, y)))
        .collect();
    assert_eq!(red, expected);
}

#[test]
fn a_hidden_attribute_renders_byte_identical_to_an_empty_body() {
    let page = |body: &str| {
        format!(
            "<!doctype html><html><head><style>body{{margin:0;background:#fff;color:#000}}</style></head>\
             <body>{body}</body></html>"
        )
    };
    let options = RenderOptions::new(400, 200);
    let hidden = render_html_to_png(&page("<div hidden>xx</div>"), &options)
        .expect("render with a hidden div succeeds");
    let empty = render_html_to_png(&page(""), &options).expect("render of an empty body succeeds");

    assert_eq!(
        hidden, empty,
        "`[hidden]` must generate no box (WHATWG HTML §15.3.1, #133)"
    );
}

/// Text paints exactly where layout put it (#134): splitting the same words
/// across inline elements, including a run that starts with a space after a
/// closing tag or wraps mid-run, renders the same pixels as one plain run.
#[test]
fn text_split_across_inline_elements_renders_like_one_plain_run() {
    let page = |body: &str| {
        format!(
            "<!doctype html><html><head><style>body{{margin:0;background:#fff;color:#000}}\
             div{{width:120px}}</style></head><body><div>{body}</div></body></html>"
        )
    };
    let options = RenderOptions::new(200, 200);
    let plain = render_html_to_png(&page("marked here and more words that wrap"), &options)
        .expect("plain render succeeds");
    let split = render_html_to_png(
        &page("<span>marked here</span> and <span>more words that</span> wrap"),
        &options,
    )
    .expect("split render succeeds");

    assert_eq!(
        split, plain,
        "a space after a closing inline tag and a mid-run wrap must not move any glyph"
    );
}

#[test]
fn visibility_hidden_renders_same_as_empty_box_while_preserving_sibling_layout() {
    let with_visibility_hidden = "<!doctype html><html><head><style>\
                                  body{margin:0;background:#fff}\
                                  #hidden{visibility:hidden;background:red;height:50px}\
                                  #sibling{background:blue;height:50px}\
                                  </style></head>\
                                  <body><div id=\"hidden\">Hidden text content</div>\
                                  <div id=\"sibling\">Following sibling</div></body></html>";

    let without_bg_and_text = "<!doctype html><html><head><style>\
                               body{margin:0;background:#fff}\
                               #hidden{height:50px}\
                               #sibling{background:blue;height:50px}\
                               </style></head>\
                               <body><div id=\"hidden\"></div>\
                               <div id=\"sibling\">Following sibling</div></body></html>";

    let options = RenderOptions::new(400, 200);
    let bytes_hidden =
        render_html_to_png(with_visibility_hidden, &options).expect("render hidden succeeds");
    let bytes_empty =
        render_html_to_png(without_bg_and_text, &options).expect("render empty succeeds");

    assert_eq!(
        bytes_hidden, bytes_empty,
        "visibility:hidden must render identically to a box with no background and no text"
    );

    let with_visibility_collapse = "<!doctype html><html><head><style>\
                                    body{margin:0;background:#fff}\
                                    #hidden{visibility:collapse;background:red;height:50px}\
                                    #sibling{background:blue;height:50px}\
                                    </style></head>\
                                    <body><div id=\"hidden\">Hidden text content</div>\
                                    <div id=\"sibling\">Following sibling</div></body></html>";
    let bytes_collapse =
        render_html_to_png(with_visibility_collapse, &options).expect("render collapse succeeds");
    assert_eq!(
        bytes_collapse, bytes_empty,
        "visibility:collapse outside tables must render identically to visibility:hidden"
    );
}

#[test]
fn visible_child_inside_hidden_parent_paints_and_matches_golden() {
    let html = "<!doctype html><html><head><style>\
                body{margin:0;background:#fff}\
                #parent{visibility:hidden;background:red;width:200px;height:100px}\
                #child{visibility:visible;background:#00ff00;width:100px;height:50px}\
                </style></head>\
                <body><div id=\"parent\"><div id=\"child\">Visible child</div></div></body></html>";

    let options = RenderOptions::new(320, 240);
    let bytes = render_html_to_png(html, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    // Parent background (red) must NOT be drawn; body's white background shows through outside child
    assert_eq!(
        frame.pixel(150, 20),
        Some(graphics::Color::WHITE),
        "parent background must not be painted"
    );

    // Child background (green) MUST be drawn
    assert_eq!(
        frame.pixel(80, 40),
        Some(GREEN),
        "child background must be painted"
    );

    assert_matches_golden(&frame, &golden_path("visibility_child.png"));
}

#[test]
fn input_text_paints_value_inside_visible_border_in_golden_test() {
    let options = RenderOptions::new(160, 60);
    let html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><input type=\"text\" value=\"hi\"></body></html>";
    let png_bytes = render_html_to_png(html, &options).expect("render succeeds");
    let frame = decode_png(&png_bytes).expect("output must be a valid PNG");
    assert_matches_golden(&frame, &golden_path("input_text.png"));
}

#[test]
fn input_text_has_visible_border_and_text() {
    let options = RenderOptions::new(160, 60);
    let html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><input type=\"text\" value=\"hi\"></body></html>";
    let png_bytes = render_html_to_png(html, &options).expect("render succeeds");
    let frame = decode_png(&png_bytes).expect("output must be a valid PNG");

    let border_gray = graphics::Color::rgb(0x76, 0x76, 0x76);
    assert_eq!(
        frame.pixel(8, 8),
        Some(border_gray),
        "<input> must paint top-left border"
    );
    assert_eq!(
        frame.pixel(8, 15),
        Some(border_gray),
        "<input> must paint left border"
    );
    let black = graphics::Color::rgb(0x00, 0x00, 0x00);
    let inner_has_black = (10..30).any(|x| (9..25).any(|y| frame.pixel(x, y) == Some(black)));
    assert!(
        inner_has_black,
        "<input value=\"hi\"> must paint text inside border"
    );
}

#[test]
fn select_paints_only_selected_option() {
    let options = RenderOptions::new(160, 60);
    let selected_two_html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><select><option>one</option><option selected>two</option></select></body></html>";
    let only_two_html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><select><option>two</option></select></body></html>";
    let selected_longer_html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><select><option selected>longer</option><option>two</option></select></body></html>";

    let two_bytes = render_html_to_png(selected_two_html, &options).expect("render selected two");
    let baseline_two_bytes = render_html_to_png(only_two_html, &options).expect("render only two");
    let longer_bytes =
        render_html_to_png(selected_longer_html, &options).expect("render selected longer");

    assert_eq!(
        two_bytes, baseline_two_bytes,
        "<select> with selected 'two' must paint identically to <select> having only 'two'"
    );
    assert_ne!(
        two_bytes, longer_bytes,
        "selected 'two' and selected 'longer' must produce different output"
    );
}

#[test]
fn textarea_yields_one_text_child_and_paints_it_literally() {
    let html = "<textarea><b>x</b></textarea>";
    let outcome = dom::parse(html).expect("parse succeeds");
    let tree = outcome.into_tree();
    let root = tree.document();
    let textarea = tree
        .descendants(root)
        .find(|&node| tree.tag(node).is_ok_and(|t| t.as_str() == "textarea"))
        .expect("textarea element");
    let children: Vec<_> = tree.children(textarea).collect();
    assert_eq!(children.len(), 1, "<textarea> must yield exactly one child");
    let kind = tree.node_kind(children[0]).expect("child node kind");
    let text = match kind {
        dom::NodeKind::Text(content) => content.as_str(),
        _ => panic!("child must be a text node"),
    };
    assert_eq!(text, "<b>x</b>", "content must be literal <b>x</b>");

    let options = RenderOptions::new(160, 80);
    let literal_html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><textarea><b>x</b></textarea></body></html>";
    let escaped_html = "<!DOCTYPE html><html><body style=\"margin: 8px; background: #ffffff;\"><textarea>&lt;b&gt;x&lt;/b&gt;</textarea></body></html>";
    let rendered = render_html_to_png(literal_html, &options).expect("render literal");
    let escaped_rendered = render_html_to_png(escaped_html, &options).expect("render escaped");
    assert_eq!(
        rendered, escaped_rendered,
        "<textarea><b>x</b></textarea> must paint literally, matching escaped markup"
    );
}

fn layout_for_html(html: &str, width: i32, height: i32) -> LayoutBoxTree {
    let dom_tree = alloy::application::html_parse::parse_html(html).expect("html parse succeeds");
    let snapshot = snapshot(&dom_tree, dom_tree.document());
    let sheets = collect_style_sheets(&snapshot).expect("collect sheets succeeds");
    let constraints = ViewportConstraints::new(
        Au::from_whole_px(width).expect("valid width Au"),
        Au::from_whole_px(height).expect("valid height Au"),
    );
    let sheets = sheets.matching_viewport(&constraints);
    let styled_tree = UaCascade::new()
        .resolve(&snapshot, &sheets)
        .expect("styled tree resolution succeeds");
    let measurer = FontBackedMeasurer::new(
        std::sync::Arc::new(SyntheticFontProvider::new()),
        alloy::application::paint::DEFAULT_FONT,
    );
    BlockLayout::new(measurer)
        .layout(&styled_tree, &constraints)
        .expect("layout succeeds")
}

#[test]
fn outline_paints_outside_border_box_and_leaves_layout_identical() {
    let with_outline = "<!doctype html><html><head><style>\
                        body{margin:0;background:#fff}\
                        #box{margin:20px;width:100px;height:100px;border:2px solid #0000ff;\
                        color:#0000ff;outline:3px solid #ff0000;outline-offset:2px}\
                        </style></head>\
                        <body><div id=\"box\"></div></body></html>";

    let without_outline = "<!doctype html><html><head><style>\
                           body{margin:0;background:#fff}\
                           #box{margin:20px;width:100px;height:100px;border:2px solid #0000ff;\
                           color:#0000ff}\
                           </style></head>\
                           <body><div id=\"box\"></div></body></html>";

    let layout_with = layout_for_html(with_outline, 320, 240);
    let layout_without = layout_for_html(without_outline, 320, 240);
    assert_eq!(
        layout_with, layout_without,
        "outline and outline-offset must not alter layout box tree"
    );

    let options = RenderOptions::new(320, 240);
    let bytes = render_html_to_png(with_outline, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    let red = Color::rgb(255, 0, 0);
    let blue = Color::rgb(0, 0, 255);
    let white = Color::WHITE;

    // 2-5px outside border box (x/y: 15..18 and 126..129) must be red outline.
    assert_eq!(
        frame.pixel(16, 50),
        Some(red),
        "left outline must be red (4px outside border box)"
    );
    assert_eq!(
        frame.pixel(50, 16),
        Some(red),
        "top outline must be red (4px outside border box)"
    );
    assert_eq!(
        frame.pixel(127, 50),
        Some(red),
        "right outline must be red (3px outside border box)"
    );
    assert_eq!(
        frame.pixel(50, 127),
        Some(red),
        "bottom outline must be red (3px outside border box)"
    );

    // Gap 0-2px outside border box (x/y: 18..20 and 124..126) must be white (background).
    assert_eq!(
        frame.pixel(19, 50),
        Some(white),
        "gap between border and outline must be white"
    );
    assert_eq!(frame.pixel(50, 19), Some(white), "top gap must be white");
    assert_eq!(frame.pixel(125, 50), Some(white), "right gap must be white");
    assert_eq!(
        frame.pixel(50, 125),
        Some(white),
        "bottom gap must be white"
    );

    // Border box edges (x/y: 20..22 and 122..124) must be blue border.
    assert_eq!(frame.pixel(21, 50), Some(blue), "left border must be blue");
    assert_eq!(frame.pixel(50, 21), Some(blue), "top border must be blue");
    assert_eq!(
        frame.pixel(123, 50),
        Some(blue),
        "right border must be blue"
    );
    assert_eq!(
        frame.pixel(50, 123),
        Some(blue),
        "bottom border must be blue"
    );
}

/// `<p>a</p><hr><p>b</p>` with no author rule for `hr` (issue #82).
const HR_PAGE: &str = "<!doctype html><html><head><style>body{margin:0;background:#fff;color:#000}</style></head>\
                       <body><p>a</p><hr><p>b</p></body></html>";

/// A pixel of the UA `hr` rule's `color: gray` border over the white page:
/// neutral (the `inset` style paints solid until stroke styles rasterize —
/// MANIFEST "Border simplifications"), never the background, and the 2px
/// rule's edges blend with white where it sits at a fractional `y`.
fn is_rule_gray(pixel: Option<Color>) -> bool {
    pixel.is_some_and(|color| {
        let (red, green, blue) = (color.red(), color.green(), color.blue());
        color != Color::WHITE && red == green && green == blue && red >= 0x80
    })
}

#[test]
fn hr_paints_a_full_width_gray_rule_between_the_paragraphs() {
    let options = RenderOptions::new(200, 120);
    let bytes = render_html_to_png(HR_PAGE, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    let rule_rows: Vec<u32> = (0..frame.height())
        .filter(|&row| (0..frame.width()).all(|column| is_rule_gray(frame.pixel(column, row))))
        .collect();
    let (Some(&top), Some(&bottom)) = (rule_rows.first(), rule_rows.last()) else {
        panic!("expected at least one full-width gray row (the hr's border)");
    };
    assert!(
        bottom.saturating_sub(top) < 3,
        "a 1px top and a 1px bottom border with no content between, at most 3 blended rows: {rule_rows:?}"
    );

    let has_ink = |rows: core::ops::Range<u32>| {
        rows.into_iter().any(|row| {
            (0..frame.width()).any(|column| {
                frame
                    .pixel(column, row)
                    .is_some_and(|color| color.red() < 0x40)
            })
        })
    };
    assert!(has_ink(0..top), "\"a\" is painted above the rule");
    assert!(
        has_ink(bottom.saturating_add(1)..frame.height()),
        "\"b\" is painted below the rule"
    );
}

#[test]
fn hr_matches_golden() {
    let options = RenderOptions::new(200, 120);
    let bytes = render_html_to_png(HR_PAGE, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");
    assert_matches_golden(&frame, &golden_path("hr.png"));
}

/// `<img width="100" height="50">` with no author size and no `src` (issue #83).
const IMG_ATTRS_PAGE: &str = "<!doctype html><html><head><style>body{margin:0;background:#fff;color:#000}</style></head>\
                              <body><img width=\"100\" height=\"50\" style=\"background:red\"></body></html>";

#[test]
fn img_width_and_height_attributes_paint_a_100_by_50_box() {
    let options = RenderOptions::new(200, 100);
    let bytes = render_html_to_png(IMG_ATTRS_PAGE, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    assert_eq!(frame.pixel(0, 0), Some(RED), "the box starts at the origin");
    assert_eq!(frame.pixel(99, 49), Some(RED), "and is 100×50");
    assert_eq!(frame.pixel(100, 0), Some(Color::WHITE), "no wider");
    assert_eq!(frame.pixel(0, 50), Some(Color::WHITE), "no taller");
    assert_matches_golden(&frame, &golden_path("img_attributes.png"));
}

/// `alloy render` fetches nothing, so every `<img>` is unavailable and shows
/// its `alt` text (WHATWG HTML §15.4.2, issue #83).
#[test]
fn an_img_without_its_image_paints_its_alt_text() {
    let page = |img: &str| {
        format!(
            "<!doctype html><html><head><style>body{{margin:0;background:#fff;color:#000}}</style></head>\
             <body>{img}</body></html>"
        )
    };
    let options = RenderOptions::new(400, 200);
    let with_alt = render_html_to_png(&page("<img alt=\"hello world\">"), &options).unwrap();
    let bare = render_html_to_png(&page("<img>"), &options).unwrap();
    assert_ne!(with_alt, bare, "the alt text is drawn");

    let frame = decode_png(&with_alt).expect("valid PNG");
    let inked =
        (0..20).any(|row| (0..100).any(|column| frame.pixel(column, row) != Some(Color::WHITE)));
    assert!(inked, "the text sits at the image's place, top left");
}

const BLUE: Color = Color::rgb(0, 0, 255);

/// Renders `body` (with `body_style`) at 20×20, every discovered image decoded
/// to `pixels` under the id the discoverer requested it with — so the ids
/// layout's natural-size lookup and the painter read back are the real ones
/// (issue #83).
fn render_with_decoded_images(
    body_style: &str,
    body: &str,
    pixels: &graphics::Framebuffer,
) -> graphics::Framebuffer {
    use browser::{ImageStore, MarkupDiscoverer, SubresourceDiscoverer, SubresourceRequest};

    let markup = format!(
        "<!doctype html><html><head><style>body{{background:#fff;{body_style}}}</style></head>\
         <body>{body}</body></html>"
    );
    let tree = dom::parse(&markup).unwrap().into_tree();
    let base = network::Url::parse("http://example.invalid/").unwrap();
    let found = MarkupDiscoverer.discover(&snapshot(&tree, tree.document()), &base);
    let mut images = ImageStore::new();
    for request in &found {
        if let SubresourceRequest::Image(image) = request {
            images.insert(image.id(), pixels.clone()).unwrap();
        }
    }
    let surface = graphics::SurfaceSize::new(20, 20).unwrap();
    alloy::render_dom(&tree, css::StyleSheetSet::new(), &images, surface).unwrap()
}

fn solid(color: Color) -> graphics::Framebuffer {
    graphics::Framebuffer::filled(graphics::SurfaceSize::new(4, 4).unwrap(), color).unwrap()
}

/// A 2×1 image: a red pixel, then a blue one.
fn red_then_blue() -> graphics::Framebuffer {
    let size = graphics::SurfaceSize::new(2, 1).unwrap();
    graphics::Framebuffer::from_rgba8(size, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap()
}

#[test]
fn a_decoded_image_lays_its_img_out_at_its_natural_size() {
    let frame = render_with_decoded_images("margin:0", "<img src=\"pic.png\">", &solid(RED));

    assert_eq!(frame.pixel(0, 0), Some(RED));
    assert_eq!(frame.pixel(3, 3), Some(RED));
    assert_eq!(frame.pixel(4, 0), Some(Color::WHITE), "4 wide, not 300");
    assert_eq!(frame.pixel(0, 4), Some(Color::WHITE), "4 tall, not 150");
}

/// The painter samples the whole image whatever the box's page position: an
/// `<img>` under the UA `body { margin: 8px }` paints at (8, 8). The test above
/// sits at the origin, where page and image coordinates coincide — which is
/// how passing the content box as the image source went unnoticed.
#[test]
fn a_decoded_image_away_from_the_origin_paints_its_whole_box() {
    let frame = render_with_decoded_images("", "<img src=\"pic.png\">", &solid(RED));

    assert_eq!(frame.pixel(8, 8), Some(RED), "its top-left corner");
    assert_eq!(frame.pixel(11, 11), Some(RED), "its bottom-right corner");
    assert_eq!(
        frame.pixel(7, 8),
        Some(Color::WHITE),
        "the margin stays blank"
    );
    assert_eq!(frame.pixel(12, 8), Some(Color::WHITE), "4 wide");
}

/// A box the attributes size larger than the image shows the whole image
/// scaled into it, not its top-left corner cropped.
#[test]
fn a_decoded_image_scaled_by_its_attributes_fills_its_box() {
    let frame = render_with_decoded_images(
        "margin:0",
        "<img src=\"pic.png\" width=\"16\" height=\"8\">",
        &red_then_blue(),
    );

    assert_eq!(
        frame.pixel(0, 0),
        Some(RED),
        "the left half is the red pixel"
    );
    assert_eq!(frame.pixel(7, 7), Some(RED));
    assert_eq!(
        frame.pixel(8, 0),
        Some(BLUE),
        "the right half is the blue pixel"
    );
    assert_eq!(frame.pixel(15, 7), Some(BLUE));
    assert_eq!(frame.pixel(16, 0), Some(Color::WHITE), "16 wide");
    assert_eq!(frame.pixel(0, 8), Some(Color::WHITE), "8 tall");
}

#[test]
fn loading_hides_alt_text_and_failure_reveals_it_through_render_dom() {
    use browser::{ImageStore, MarkupDiscoverer, SubresourceDiscoverer, SubresourceRequest};

    let markup = "<!doctype html><html><head><style>body{margin:0;background:#fff;color:#000}</style></head>\
                  <body><img src=\"pic.png\" alt=\"hello world\"></body></html>";
    let tree = dom::parse(markup).unwrap().into_tree();
    let base = network::Url::parse("http://example.invalid/").unwrap();
    let found = MarkupDiscoverer.discover(&snapshot(&tree, tree.document()), &base);
    let image_id = found
        .iter()
        .find_map(|request| match request {
            SubresourceRequest::Image(image) => Some(image.id()),
            SubresourceRequest::Stylesheet(_) => None,
        })
        .expect("image discovered");

    let surface = graphics::SurfaceSize::new(120, 30).unwrap();
    let mut loading = ImageStore::new();
    loading.mark_loading(image_id);
    let loading_frame =
        alloy::render_dom(&tree, css::StyleSheetSet::new(), &loading, surface).unwrap();
    let loading_inked = (0..30)
        .any(|row| (0..120).any(|column| loading_frame.pixel(column, row) != Some(Color::WHITE)));
    assert!(!loading_inked, "loading image hides alt text");

    let mut failed = ImageStore::new();
    failed.mark_failed(image_id);
    let failed_frame =
        alloy::render_dom(&tree, css::StyleSheetSet::new(), &failed, surface).unwrap();
    let failed_inked = (0..30)
        .any(|row| (0..120).any(|column| failed_frame.pixel(column, row) != Some(Color::WHITE)));
    assert!(failed_inked, "failed image reveals alt text");
}

#[test]
fn alt_text_line_fragments_do_not_double_paint_background_or_outline() {
    let markup = "<!doctype html><html><head><style>body{margin:8px;background:#fff}</style></head>\
                  <body><img alt=\"hi\" style=\"width:80px;height:40px;color:transparent;background:rgba(255,0,0,0.5);outline:2px solid #00f\"></body></html>";
    let options = RenderOptions::new(100, 60);
    let bytes = render_html_to_png(markup, &options).expect("render succeeds");
    let frame = decode_png(&bytes).expect("valid PNG");

    // In the lower-right of the 80x40 box (below the 1-line "hi" text), the
    // background is painted once; inside the text line rect (8..27, 8..27),
    // pixels must match that single-painted background rather than darkening
    // from a second fill or turning blue from a second outline.
    let single_bg = frame.pixel(70, 40);
    assert_eq!(frame.pixel(8, 8), single_bg);
    assert_eq!(frame.pixel(15, 15), single_bg);
}

/// A plain flex menu draws its links side by side, not on top of each other
/// (issue #441).
#[test]
fn a_flex_menu_of_plain_links_matches_golden_reference() {
    let html = "<!doctype html><style>nav { display: flex }</style>\
                <nav><a style=background:#f99>Home page</a><a style=background:#9f9>About us</a>\
                <a style=background:#99f>Contact</a></nav>";
    let options = RenderOptions::new(320, 48);
    let png_bytes = render_html_to_png(html, &options).expect("render succeeds");
    let frame = decode_png(&png_bytes).expect("output must be a valid PNG");
    assert_matches_golden(&frame, &golden_path("flex_menu.png"));
}

#[test]
fn a_rem_outline_reads_the_root_font_size() {
    let page = |outline: &str| {
        format!(
            "<!doctype html><html><head><style>html{{font-size:20px}}body{{margin:0;background:#fff}}\
             #box{{margin:30px;width:50px;height:50px;font-size:10px;outline:{outline} solid #f00}}\
             </style></head><body><div id=\"box\"></div></body></html>"
        )
    };
    let options = RenderOptions::new(160, 160);
    let render = |outline| render_html_to_png(&page(outline), &options).expect("render succeeds");

    assert_eq!(render("0.5rem"), render("10px"));
}
