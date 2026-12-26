//! List markers on the page (issue #71), with the deterministic synthetic font.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;

use alloy::{RenderOptions, render_dom_with_links, render_html_to_png};
use browser::ImageStore;
use css::StyleSheetSet;
use graphics::golden::assert_matches_golden;
use graphics::{Framebuffer, SoftwareCpuBackend, SurfaceSize, SyntheticFontProvider, decode_png};

fn render(body: &str) -> Framebuffer {
    let markup = format!("<!doctype html><html><body>{body}</body></html>");
    let png = render_html_to_png(&markup, &RenderOptions::new(240, 160)).expect("render succeeds");
    decode_png(&png).expect("a valid PNG")
}

fn golden(name: &str, body: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name);
    assert_matches_golden(&render(body), &path);
}

/// Whether anything is drawn left of `column`.
fn is_drawn_left_of(frame: &Framebuffer, column: u32) -> bool {
    let corner = frame.size();
    let blank = frame.pixel(
        corner.width().saturating_sub(1),
        corner.height().saturating_sub(1),
    );
    (0..frame.size().height()).any(|y| (0..column).any(|x| frame.pixel(x, y) != blank))
}

#[test]
fn an_ordered_list_matches_its_golden() {
    golden("ordered_list.png", "<ol><li>one<li>two<li>three</ol>");
}

#[test]
fn every_marker_shape_matches_its_golden() {
    golden(
        "list_shapes.png",
        "<ul><li>disc<ul><li>circle<ul><li>square</ul></ul></ul>\
         <details><summary>closed</summary></details>\
         <details open><summary>open</summary></details>",
    );
}

/// The list's padding, where markers hang, starts at the body's 8px margin and
/// the content at 48px.
#[test]
fn list_style_none_draws_no_marker() {
    assert!(is_drawn_left_of(&render("<ol><li>x</ol>"), 46));
    let none = render("<ol style='list-style: none'><li>x</ol>");
    assert!(!is_drawn_left_of(&none, 46));
}

#[test]
fn an_item_that_clips_its_content_keeps_its_marker() {
    let clipped = render("<ul><li style='overflow: hidden'>x</ul>");
    assert_eq!(clipped, render("<ul><li>x</ul>"));
}

/// How many link targets of `markup` lead to `/x`.
fn link_targets(markup: &str) -> usize {
    let tree = dom::parse(markup).unwrap().into_tree();
    let fonts = Arc::new(SyntheticFontProvider::new());
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(&fonts));
    let (_, links) = render_dom_with_links(
        &tree,
        StyleSheetSet::new(),
        &ImageStore::new(),
        SurfaceSize::new(240, 160).unwrap(),
        &fonts,
        &mut backend,
    )
    .expect("render succeeds");
    format!("{links:?}").matches("href: \"/x\"").count()
}

#[test]
fn a_marker_is_part_of_the_link_around_its_item() {
    // The bullet's own square is a target, left of the text.
    assert!(link_targets("<a href=/x><ul><li>x</li></ul></a>") >= 3);
}

#[test]
fn a_clipped_items_marker_stays_part_of_its_link() {
    let open = link_targets("<a href=/x><ul><li>x</li></ul></a>");
    let clipped = link_targets("<a href=/x><ul><li style=overflow:hidden>x</li></ul></a>");

    assert_eq!(clipped, open);
}

#[test]
fn a_disclosure_triangle_of_a_huge_font_is_drawn() {
    for details in ["<details>", "<details open>"] {
        render(&format!(
            "{details}<summary style='font-size:200000px'>x</summary></details>"
        ));
    }
}
