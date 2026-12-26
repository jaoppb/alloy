//! `line-height` and the strut (CSS 2.1 §10.8.1, #56).
//!
//! `BlockLayout::monospace` sets a 16px face 12.8px above the baseline and
//! 6.4px below it, with no line gap. The strut tests use `FontBackedMeasurer`
//! over `SyntheticFontProvider`: 12.8px above, 3.2px below.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use css::{
    BlockLayout, CascadeResolver, ComputedText, CssError, DomSnapshot, FontBackedMeasurer,
    LayoutBox, LayoutEngine, ShapedRun, ShapedText, TextMeasurer, TextRun, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::{Au, DecorationMetrics, FaceMetrics, FontId, FontSize, SyntheticFontProvider};

/// `0.8 * 16px`, `0.4 * 16px` and their sum, in `Au` raw units.
const ASCENT: i32 = 819;
const CONTENT: i32 = 1228;

const fn px(pixels: i32) -> i32 {
    pixels.saturating_mul(64)
}

struct Laid {
    dom: DomSnapshot,
    boxes: css::LayoutBoxTree,
}

impl Laid {
    fn with(measurer: impl TextMeasurer + 'static, body: &str) -> Self {
        let markup = format!("<style>body {{ margin: 0 }}</style><body>{body}</body>");
        let tree = dom::parse(&markup).unwrap().into_tree();
        let dom = snapshot(&tree, tree.document());
        let styled = UaCascade::new()
            .resolve(&dom, &collect_style_sheets(&dom))
            .unwrap();
        let viewport = ViewportConstraints::new(
            Au::from_whole_px(800).unwrap(),
            Au::from_whole_px(600).unwrap(),
        );
        let boxes = BlockLayout::new(measurer)
            .layout(&styled, &viewport)
            .unwrap();
        Self { dom, boxes }
    }

    fn monospace(body: &str) -> Self {
        Self::with(css::MonospaceMetrics::new(), body)
    }

    fn synthetic(body: &str) -> Self {
        let provider = Arc::new(SyntheticFontProvider::new());
        Self::with(FontBackedMeasurer::new(provider), body)
    }

    fn fragments(&self, id: &str) -> Vec<&LayoutBox> {
        let node = self
            .dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
            .unwrap_or_else(|| panic!("no element with id=\"{id}\""));
        self.boxes.fragments_of(node).collect()
    }

    fn first(&self, id: &str) -> &LayoutBox {
        self.fragments(id).first().copied().expect("a fragment")
    }

    fn height(&self, id: &str) -> i32 {
        self.first(id).content().size().height().raw()
    }

    fn top(&self, id: &str) -> i32 {
        self.first(id).content().min_y().raw()
    }
}

#[test]
fn a_line_is_as_tall_as_its_line_height_with_the_text_centred_in_it() {
    let laid = Laid::monospace("<div id=d style='line-height:60px'><span id=s>a</span></div>");
    let leading = px(60) - CONTENT;

    assert_eq!(laid.height("d"), px(60));
    assert_eq!(laid.top("s"), leading / 2);
    assert_eq!(
        laid.height("s"),
        CONTENT,
        "the box is the content area, not the line height"
    );
}

#[test]
fn an_odd_leading_puts_the_spare_unit_below() {
    // 1229 - 1228 leaves one `Au`: none above, one below.
    let laid =
        Laid::monospace("<div id=d style='line-height:19.203125px'><span id=s>a</span></div>");

    assert_eq!(laid.height("d"), CONTENT + 1);
    assert_eq!(laid.top("s"), 0);
}

#[test]
fn a_small_line_height_overlaps_lines() {
    let laid = Laid::monospace("<div id=d style='line-height:4px'><span id=s>a<br>b</span></div>");
    let tops: Vec<i32> = laid
        .fragments("s")
        .iter()
        .map(|fragment| fragment.content().min_y().raw())
        .collect();

    assert_eq!(laid.height("d"), px(8));
    assert!(matches!(tops.as_slice(), [first, second] if second - first == px(4)));
}

/// A face with a 4px line gap.
struct Gapped;

impl TextMeasurer for Gapped {
    fn measure(&self, _run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        let metrics = FaceMetrics::new(
            Au::from_raw(px(10)),
            Au::from_raw(px(2)),
            Au::from_raw(px(4)),
            DecorationMetrics::default(),
        );
        Ok(ShapedText::new(ShapedRun::new(
            FontId::new(1),
            FontSize::new(style.font_size()),
            metrics,
            [],
        )))
    }
}

#[test]
fn a_normal_line_includes_the_line_gap() {
    let laid = Laid::with(Gapped, "<div id=d><span id=s>a</span></div>");

    assert_eq!(laid.height("d"), px(16));
    assert_eq!(laid.top("s"), px(2), "half the gap goes above");
}

#[test]
fn a_factor_is_inherited_as_a_factor_and_a_percentage_as_a_length() {
    let factor = Laid::monospace(
        "<div style='line-height:2'><div id=d style='font-size:32px'>a</div></div>",
    );
    let percentage = Laid::monospace(
        "<div style='line-height:200%'><div id=d style='font-size:32px'>a</div></div>",
    );

    assert_eq!(factor.height("d"), px(64));
    assert_eq!(percentage.height("d"), px(32));
}

#[test]
fn a_negative_line_height_is_refused() {
    for value in ["-4px", "-1", "-50%"] {
        let laid = Laid::monospace(&format!("<div id=d style='line-height:{value}'>a</div>"));

        assert_eq!(laid.height("d"), CONTENT, "{value}");
    }
}

#[test]
fn a_lone_inline_block_gains_the_descent_below_it() {
    let laid = Laid::synthetic(
        "<div id=d><span style='display:inline-block;width:10px;height:30px'></span></div>",
    );

    assert_eq!(laid.height("d"), px(30) + 204);
}

#[test]
fn the_container_holds_up_a_line_of_small_spans() {
    let laid = Laid::synthetic(
        "<div id=d style='line-height:50px'><span style='line-height:10px'>a</span></div>",
    );

    assert_eq!(laid.height("d"), px(50));
}

#[test]
fn a_span_line_height_counts_when_only_its_child_has_text() {
    let laid = Laid::monospace(
        "<div id=d><span style='line-height:40px'><b style='line-height:10px'>a</b></span></div>",
    );

    assert_eq!(laid.height("d"), px(40));
}

#[test]
fn an_empty_inline_box_never_makes_a_line_taller() {
    let laid =
        Laid::monospace("<div id=d>a<span style='line-height:90px'><i id=e></i></span></div>");
    let empty_only = Laid::monospace("<div id=d>a<span style='line-height:90px'></span></div>");

    assert_eq!(empty_only.height("d"), CONTENT);
    assert!(!laid.fragments("e").is_empty(), "it keeps its place");
}

#[test]
fn a_br_counts_its_own_line_height_on_a_line_with_text() {
    let laid = Laid::monospace("<div id=d>a<br style='line-height:40px'></div>");

    assert_eq!(laid.height("d"), px(40));
}

#[test]
fn an_atom_on_the_baseline_leaves_the_text_above_the_descent() {
    let laid = Laid::monospace(
        "<div id=d><span id=s>a</span><span id=b style='display:inline-block;width:5px;height:40px'></span></div>",
    );

    assert_eq!(laid.top("b"), 0);
    assert_eq!(laid.top("s"), px(40) - ASCENT);
    assert_eq!(laid.height("d"), px(40) + CONTENT - ASCENT);
}

#[test]
fn flex_text_labels_and_alt_text_take_their_containers_strut() {
    let flex = Laid::monospace("<div id=d style='display:flex;line-height:60px'>a</div>");
    let label = Laid::monospace("<input id=d value=ok style='line-height:60px'>");
    let alt = Laid::monospace("<img id=d alt=ok style='display:block;line-height:60px'>");

    assert_eq!(flex.height("d"), px(60));
    assert_eq!(label.height("d"), px(60));
    assert_eq!(alt.height("d"), px(60));
}
