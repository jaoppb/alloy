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

#[test]
fn a_marker_is_part_of_the_link_around_its_item() {
    let markup = "<a href=/x><ul><li>x</li></ul></a>";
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
    let listed = format!("{links:?}");
    // The bullet's own square is a target, left of the text.
    assert!(listed.matches("href: \"/x\"").count() >= 3, "{listed}");
}
