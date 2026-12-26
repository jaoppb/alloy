//! Paint draws the glyphs layout placed, in the faces the measurer named, and
//! looks no character up itself (ADR-0031, #56).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use alloy::paint_box_tree;
use css::{
    BlockLayout, CascadeResolver, ComputedText, CssError, LayoutEngine, ShapedGlyph, ShapedRun,
    ShapedText, TextMeasurer, TextRun, UaCascade, ViewportConstraints, collect_style_sheets,
    snapshot,
};
use graphics::{
    Au, DecorationMetrics, DisplayCommand, DisplayListBuilder, FaceMetrics, FontId, FontSize,
    GlyphId, SyntheticFontProvider,
};

const fn au(pixels: i32) -> Au {
    match Au::from_whole_px(pixels) {
        Some(value) => value,
        None => panic!("test pixel values fit in Au"),
    }
}

/// The first character in face 1, the rest in face 2, each 10px wide.
struct TwoFaces;

impl TextMeasurer for TwoFaces {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        let metrics = FaceMetrics::new(au(12), au(4), Au::ZERO, DecorationMetrics::default());
        let glyph = |start: usize| {
            ShapedGlyph::new(GlyphId::new(1), au(10), start..start.saturating_add(1))
        };
        let size = FontSize::new(style.font_size());
        let split = run.as_str().len().min(1);
        let first = ShapedRun::new(FontId::new(1), size, metrics, (0..split).map(glyph));
        let rest = ShapedRun::new(
            FontId::new(2),
            size,
            metrics,
            (split..run.as_str().len()).map(glyph),
        );
        Ok(ShapedText::new(first).followed_by(rest))
    }
}

/// Each `DrawText` of `body` as its face and the x and y of its glyphs.
fn drawn(body: &str) -> Vec<(FontId, Vec<(Au, Au)>)> {
    let markup = format!("<style>body {{ margin: 0 }}</style><body>{body}</body>");
    let tree = dom::parse(&markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let styled = UaCascade::new()
        .resolve(&dom, &collect_style_sheets(&dom))
        .unwrap();
    let boxes = BlockLayout::new(TwoFaces)
        .layout(&styled, &ViewportConstraints::new(au(200), au(100)))
        .unwrap();
    let mut builder = DisplayListBuilder::new();
    paint_box_tree(&boxes, &styled, &SyntheticFontProvider::new(), &mut builder).unwrap();
    builder
        .build()
        .unwrap()
        .iter()
        .filter_map(|command| match command {
            &DisplayCommand::DrawText {
                ref glyphs, font, ..
            } => Some((
                font,
                glyphs
                    .iter()
                    .map(|glyph| (glyph.position().horizontal(), glyph.position().vertical()))
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn each_placed_run_is_drawn_with_its_own_face_where_layout_put_it() {
    assert_eq!(
        drawn("<div>abc</div>"),
        vec![
            (FontId::new(1), vec![(au(0), au(12))]),
            (FontId::new(2), vec![(au(10), au(12)), (au(20), au(12))]),
        ]
    );
}

#[test]
fn glyphs_move_with_their_box() {
    let moved = [
        "<div style='position:relative;left:5px;top:7px'>a</div>",
        "<div style='padding:7px 0 0 5px'>a</div>",
        "<div style='display:flex;padding:7px 0 0 5px'><div>a</div></div>",
        "<div style='padding:7px 0 0 5px'><span style='display:inline-block'>a</span></div>",
    ];
    for body in moved {
        assert_eq!(
            drawn(body),
            vec![(FontId::new(1), vec![(au(5), au(19))])],
            "{body}"
        );
    }
}

#[test]
fn a_justified_line_is_drawn_to_the_content_edge() {
    let commands = drawn("<div style='width:100px;text-align:justify'>a b cccccccccc</div>");
    let at_the_edge = commands
        .iter()
        .flat_map(|(_, glyphs)| glyphs)
        .filter(|&&glyph| glyph == (au(90), au(12)))
        .count();

    assert_eq!(at_the_edge, 1, "{commands:?}");
}

#[test]
fn every_draw_text_has_the_size_its_run_was_measured_at() {
    let markup =
        "<body><h1>x</h1><p style='font-size:40px'>y</p><p style='font-size:100000px'>z</p>";
    let tree = dom::parse(markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let styled = UaCascade::new()
        .resolve(&dom, &collect_style_sheets(&dom))
        .unwrap();
    let boxes = BlockLayout::new(TwoFaces)
        .layout(&styled, &ViewportConstraints::new(au(200), au(100)))
        .unwrap();
    let mut builder = DisplayListBuilder::new();
    paint_box_tree(&boxes, &styled, &SyntheticFontProvider::new(), &mut builder).unwrap();

    let sizes: Vec<FontSize> = builder
        .build()
        .unwrap()
        .iter()
        .filter_map(|command| match command {
            &DisplayCommand::DrawText { size, .. } => Some(size),
            _ => None,
        })
        .collect();

    assert_eq!(
        sizes,
        [
            FontSize::new(au(32)),
            FontSize::new(au(40)),
            FontSize::MAXIMUM
        ]
    );
}
