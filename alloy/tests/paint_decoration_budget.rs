//! The patterned lines of a page share one bound on their rectangles: past it
//! they are drawn solid, however many fragments there are (PR #520 review).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use alloy::paint_box_tree;
use css::{CascadeResolver, LayoutEngine, UaCascade, ViewportConstraints};
use graphics::{Au, DisplayListBuilder, SyntheticFontProvider};

/// The budget of patterned rectangles, and the glyphs and solid line of each
/// paragraph's two lines of text.
const MOST_COMMANDS: usize = (1 << 18) + 6 * PARAGRAPHS;
const PARAGRAPHS: usize = 600;

#[test]
fn many_wavy_lines_cannot_grow_the_list_without_bound() {
    let paragraph = format!("<p>{}</p>", "word ".repeat(20));
    let markup = format!(
        "<html><body style='text-decoration:underline wavy'>{}</body></html>",
        paragraph.repeat(PARAGRAPHS)
    );
    let dom_tree = dom::parse(&markup).expect("parses").into_tree();
    let snapshot = css::snapshot(&dom_tree, dom_tree.document());
    let styled_tree = UaCascade::new()
        .resolve(&snapshot, &css::collect_style_sheets(&snapshot))
        .expect("styles");
    let side = Au::from_whole_px(800).expect("in range");
    let box_tree = css::BlockLayout::new(css::MonospaceMetrics::new())
        .layout(&styled_tree, &ViewportConstraints::new(side, side))
        .expect("lays out");

    let mut builder = DisplayListBuilder::new();
    let fonts = SyntheticFontProvider::new();
    paint_box_tree(&box_tree, &styled_tree, &fonts, &mut builder).expect("paints");
    let commands = builder.build().expect("balanced").into_iter().count();

    assert!(
        commands > 1 << 17,
        "the lines are wavy at first: {commands}"
    );
    assert!(commands <= MOST_COMMANDS, "{commands}");
}
