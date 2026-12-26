//! Painting opacity and overflow clips must not recurse on the nesting depth
//! (#55, #167). The layout engine still bounds the depth, so the boxes come from
//! the mock one, which emits a box for every node at any depth.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::thread;

use alloy::{DEFAULT_FONT_SIZE, paint_box_tree};
use css::{
    CascadeResolver, LayoutBoxTree, LayoutEngine, MockLayoutEngine, StyledTree, UaCascade,
    ViewportConstraints,
};
use graphics::{Au, DisplayCommand, DisplayListBuilder, FontId, SyntheticFontProvider};

const DEPTH: usize = 5_000;

fn on_stack_of<T: Send + 'static>(bytes: usize, work: impl FnOnce() -> T + Send + 'static) -> T {
    thread::Builder::new()
        .stack_size(bytes)
        .spawn(work)
        .expect("spawns")
        .join()
        .expect("fits the stack")
}

fn nested_boxes() -> (StyledTree, LayoutBoxTree) {
    let open = "<div style='overflow:hidden;opacity:0.5'>".repeat(DEPTH);
    let markup = format!("<html><body>{open}deep</body></html>");
    let dom_tree = dom::parse(&markup).expect("parses").into_tree();
    let snapshot = css::snapshot(&dom_tree, dom_tree.document());
    let sheets = css::collect_style_sheets(&snapshot);
    let styled_tree = UaCascade::new()
        .resolve(&snapshot, &sheets)
        .expect("styles");
    let side = Au::from_whole_px(100).expect("in range");
    let box_tree = MockLayoutEngine::new()
        .layout(&styled_tree, &ViewportConstraints::new(side, side))
        .expect("lays out");
    (styled_tree, box_tree)
}

#[test]
fn clips_and_opacity_paint_at_any_depth_on_a_small_stack() {
    let (styled_tree, box_tree) = on_stack_of(256 * 1024 * 1024, nested_boxes);

    let (clips, groups) = on_stack_of(64 * 1024, move || {
        let fonts = SyntheticFontProvider::new().with_size(FontId::new(1), DEFAULT_FONT_SIZE);
        let mut builder = DisplayListBuilder::new();
        paint_box_tree(&box_tree, &styled_tree, &fonts, &mut builder).expect("paints");
        let list = builder.build().expect("balanced");
        let count = |wanted: fn(&DisplayCommand) -> bool| {
            list.into_iter().filter(|command| wanted(command)).count()
        };
        (
            count(|command| matches!(command, DisplayCommand::PushClip { .. })),
            count(|command| matches!(command, DisplayCommand::PushOpacity { .. })),
        )
    });

    assert_eq!((clips, groups), (DEPTH, DEPTH));
}
