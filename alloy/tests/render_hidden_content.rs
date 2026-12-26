//! Content HTML keeps off the page is never painted (issue #92): each page is
//! byte-identical to the control holding only what may show.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;

use alloy::{RenderOptions, render_dom_with_links, render_html_to_png};
use browser::{
    ImageStore, LinkTargets, MarkupDiscoverer, SubresourceDiscoverer, SubresourceRequest,
};
use css::{StyleSheetSet, snapshot};
use graphics::golden::assert_matches_golden;
use graphics::{
    Color, Framebuffer, SoftwareCpuBackend, SurfaceSize, SyntheticFontProvider, decode_png,
};

const RED: Color = Color::rgb(0xFF, 0, 0);
fn render(body: &str) -> Vec<u8> {
    let markup = format!("<!doctype html><html><body>{body}</body></html>");
    render_html_to_png(&markup, &RenderOptions::new(160, 120)).expect("render succeeds")
}

#[test]
fn template_contents_paint_nothing() {
    assert_eq!(render("<template><p>x</p></template>"), render(""));
}

#[test]
fn a_dialog_paints_its_content_only_when_open() {
    assert_eq!(render("<dialog><p>x</p></dialog>"), render(""));
    assert_eq!(
        render("<dialog open><p>x</p></dialog>"),
        render("<div><p>x</p></div>")
    );
}

/// What the user-agent sheet gives a `<summary>`, closed and open.
const CLOSED: &str = "display: list-item; list-style: disclosure-closed inside";
const OPEN: &str = "display: list-item; list-style: disclosure-open inside";

#[test]
fn a_details_paints_past_its_summary_only_when_open() {
    let closed = render("<details><summary>S</summary><p>hidden</p></details>");
    assert_eq!(
        closed,
        render(&format!("<div><div style='{CLOSED}'>S</div></div>"))
    );
    let open = render("<details open><summary>S</summary><p>hidden</p></details>");
    assert_eq!(
        open,
        render(&format!(
            "<div><div style='{OPEN}'>S</div><p>hidden</p></div>"
        ))
    );
    assert_ne!(open, closed);
}

#[test]
fn a_details_without_a_summary_paints_the_default_label() {
    assert_eq!(
        render("<details><p>hidden</p></details>"),
        render(&format!("<div><div style='{CLOSED}'>Details</div></div>"))
    );
}

#[test]
fn disclosure_page_matches_golden_reference() {
    let png_bytes = render(
        "<details><summary>Closed</summary><p>hidden</p></details>\
         <details open><p>Open</p></details>\
         <dialog><p>hidden</p></dialog><template><p>hidden</p></template>",
    );
    let frame = decode_png(&png_bytes).expect("output must be a valid PNG");
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join("hidden_content.png");
    assert_matches_golden(&frame, &golden);
}

/// The page's pixels and link areas, its images decoded to solid red under the
/// ids the discoverer requests them with.
fn render_with_links(body: &str) -> (Framebuffer, LinkTargets) {
    let markup = format!("<!doctype html><html><body>{body}</body></html>");
    let tree = dom::parse(&markup).unwrap().into_tree();
    let base = network::Url::parse("http://example.invalid/").unwrap();
    let size = SurfaceSize::new(4, 4).unwrap();
    let mut images = ImageStore::new();
    for request in &MarkupDiscoverer.discover(&snapshot(&tree, tree.document()), &base) {
        if let SubresourceRequest::Image(image) = request {
            images
                .insert(image.id(), Framebuffer::filled(size, RED).unwrap())
                .unwrap();
        }
    }
    let fonts = Arc::new(SyntheticFontProvider::new());
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(&fonts));
    render_dom_with_links(
        &tree,
        StyleSheetSet::new(),
        &images,
        SurfaceSize::new(160, 120).unwrap(),
        &fonts,
        &mut backend,
    )
    .expect("render succeeds")
}

/// The built-in label is a node the document does not have; every lookup by
/// node id around it and after it answers as it does for a written summary.
#[test]
fn the_built_in_summary_breaks_no_link_or_image_lookup() {
    let page = |details: &str| {
        format!("<a href=/label>{details}</a>{details}<a href=/next><img src=pic.png></a>{details}")
    };
    let (generated, generated_links) = render_with_links(&page("<details></details>"));
    let (written, written_links) =
        render_with_links(&page("<details><summary>Details</summary></details>"));

    assert_eq!(generated, written, "the image is drawn after the label");
    assert_eq!(generated_links, written_links);
    let size = generated.size();
    let is_image_drawn =
        (0..size.height()).any(|y| (0..size.width()).any(|x| generated.pixel(x, y) == Some(RED)));
    assert!(is_image_drawn);
    let without_links = render_with_links("<details></details>").1;
    assert_ne!(generated_links, without_links);
}
