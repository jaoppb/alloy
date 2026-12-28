//! `text-overflow: ellipsis` in the display list and the link regions (issue
//! #57). The synthetic font at 20px advances 12px a glyph.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use alloy::{paint_box_tree, render_dom_with_links};
use browser::{ImageStore, LinkTarget, LinkTargets};
use css::{
    BlockLayout, CascadeResolver, FontBackedMeasurer, LayoutEngine, StyleSheetSet, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::{
    Au, Color, DisplayCommand, DisplayListBuilder, Point, Rect, Size, SoftwareCpuBackend,
    SurfaceSize, SyntheticFontProvider,
};

const RED: Color = Color::rgb(255, 0, 0);

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

/// `body` in a page whose `#a` is six glyphs wide and cuts what passes it.
fn page(body: &str) -> String {
    format!(
        "<style>body {{ margin: 0; font-size: 20px; line-height: 20px }} \
         #a {{ width: 72px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis }} \
         </style><body>{body}</body>"
    )
}

type Texts = Vec<(usize, Color)>;
type Lines = Vec<(Au, Au, Color)>;

/// How many glyphs each `draw_text` holds, and in what colour; and the lines
/// drawn, left edge and width in pixels.
fn drawn(body: &str) -> (Texts, Lines) {
    let tree = dom::parse(&page(body)).unwrap().into_tree();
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
    let list = builder.build().unwrap();
    let mut texts = Vec::new();
    let mut lines = Vec::new();
    for command in list.iter() {
        match command {
            DisplayCommand::DrawText { glyphs, color, .. } => {
                texts.push((glyphs.iter().count(), *color));
            }
            DisplayCommand::DrawRect { rect, color, .. } => {
                lines.push((rect.min_x(), rect.size().width(), *color));
            }
            _ => {}
        }
    }
    (texts, lines)
}

#[test]
fn the_ellipsis_has_the_containers_colour_and_decorations_only() {
    let (texts, lines) = drawn(
        "<div id=a style='color:#f00; text-decoration:underline'>\
         <span style='color:#000; text-decoration:line-through'>abcdefghij</span></div>",
    );

    assert_eq!(texts, [(1, RED), (5, Color::rgb(0, 0, 0))]);
    let under_the_ellipsis = lines.iter().filter(|line| line.0 == au(60)).count();
    assert_eq!(under_the_ellipsis, 1, "{lines:?}");
}

#[test]
fn a_box_cut_after_a_block_sibling_paints_its_ellipsis() {
    let (texts, _) = drawn("<div id=a><p style='margin:0'>ab</p>cdefghij</div>");

    assert_eq!(texts.len(), 3, "{texts:?}");
}

/// The link regions of the page.
fn links(body: &str) -> LinkTargets {
    let dom_tree = dom::parse(&page(body)).unwrap().into_tree();
    let fonts = Arc::new(SyntheticFontProvider::new());
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(&fonts));
    let (_, targets) = render_dom_with_links(
        &dom_tree,
        StyleSheetSet::default(),
        &ImageStore::new(),
        SurfaceSize::new(200, 60).unwrap(),
        &fonts,
        &mut backend,
    )
    .unwrap();
    targets
}

#[test]
fn the_end_of_a_cut_link_is_not_clickable_and_a_removed_link_is_not_one() {
    let targets = links("<div id=a>ab<a href=/cut>cdefgh</a><a href=/gone>ij</a></div>");

    let shown = Rect::new(
        Point::new(au(24), Au::ZERO),
        Size::new(au(36), au(20)).unwrap(),
    );
    // The link's box fragment and its text's.
    assert!(targets.iter().next().is_some(), "{targets:?}");
    let cut = LinkTarget::new(shown, "/cut");
    assert!(targets.iter().all(|target| *target == cut), "{targets:?}");
}
