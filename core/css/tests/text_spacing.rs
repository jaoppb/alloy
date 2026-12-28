//! `letter-spacing`, `word-spacing`, painted `justify` and the no-break space
//! (#56, #270). `BlockLayout::monospace`: every glyph advances 9.6px at the
//! 16px initial size.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::sync::{Arc, Mutex};

use css::{
    BlockLayout, CascadeResolver, ComputedText, CssError, DomSnapshot, LayoutBox, LayoutEngine,
    MonospaceMetrics, ShapedText, TextMeasurer, TextRun, UaCascade, ViewportConstraints,
    collect_style_sheets, snapshot,
};
use graphics::Au;

/// `0.6 * 16px`, in `Au` raw units.
const ADVANCE: i32 = 614;
const LINE: i32 = 1228;

const fn px(pixels: i32) -> i32 {
    pixels.saturating_mul(64)
}

struct Laid {
    dom: DomSnapshot,
    boxes: css::LayoutBoxTree,
}

impl Laid {
    fn new(body: &str) -> Self {
        Self::with(MonospaceMetrics::new(), body)
    }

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

    /// Every line fragment of every text node, in document order.
    fn text(&self) -> Vec<&LayoutBox> {
        self.boxes
            .boxes_in_document_order()
            .filter(|laid_out| laid_out.text().is_some())
            .collect()
    }

    fn height(&self, id: &str) -> i32 {
        let node = self
            .dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
            .expect("an element with that id");
        let laid_out = self.boxes.box_of(node).expect("a box");
        laid_out.content().size().height().raw()
    }

    fn widths(&self) -> Vec<i32> {
        self.text()
            .iter()
            .map(|fragment| fragment.content().size().width().raw())
            .collect()
    }

    /// Where every glyph sits across the page, in document order.
    fn glyphs(&self) -> Vec<i32> {
        self.text()
            .iter()
            .flat_map(|fragment| {
                let left = fragment.content().min_x().raw();
                fragment
                    .text()
                    .into_iter()
                    .flat_map(css::FragmentText::runs)
                    .flat_map(|run| run.glyphs().iter())
                    .map(move |glyph| left + glyph.position().horizontal().raw())
            })
            .collect()
    }
}

#[test]
fn letter_spacing_is_split_around_each_letter() {
    let laid = Laid::new("<div style='letter-spacing:10px'><span>abc</span></div>");

    assert_eq!(laid.widths(), vec![3 * (ADVANCE + px(10))]);
    assert_eq!(
        laid.glyphs(),
        vec![
            px(5),
            px(5) + ADVANCE + px(10),
            px(5) + 2 * (ADVANCE + px(10))
        ]
    );
}

#[test]
fn a_combining_mark_shares_its_letters_spacing() {
    let laid = Laid::new("<div style='letter-spacing:10px'>e\u{301}</div>");

    assert_eq!(laid.widths(), vec![2 * ADVANCE + px(10)]);
    assert_eq!(laid.glyphs(), vec![px(5), px(5) + ADVANCE]);
}

#[test]
fn word_spacing_widens_spaces_and_no_break_spaces() {
    let spaced = Laid::new("<div style='word-spacing:40px'>a b\u{a0}c</div>");

    assert_eq!(spaced.widths(), vec![5 * ADVANCE + 2 * px(40)]);
}

#[test]
fn negative_spacing_never_gives_a_fragment_a_negative_width() {
    let laid = Laid::new("<div style='letter-spacing:-40px'>abc</div>");

    assert_eq!(laid.widths(), vec![0]);
}

#[test]
fn a_space_dropped_at_a_line_end_takes_its_spacing_with_it() {
    let laid = Laid::new("<div style='width:30px;word-spacing:40px'>aa bb</div>");

    assert_eq!(laid.widths(), vec![2 * ADVANCE, 2 * ADVANCE]);
}

#[test]
fn a_justified_line_draws_its_last_word_to_the_content_edge() {
    // Three `Au` over 100px leave a remainder of two over the three gaps of
    // "a b c d", which the first two of them take.
    let laid = Laid::new("<div style='width:100.046875px;text-align:justify'>a b c d eeeeee</div>");
    let width = px(100) + 3;
    let free = width - 7 * ADVANCE;
    let gap = ADVANCE + free / 3;

    assert_eq!(free % 3, 2);
    let expected = [
        0,
        ADVANCE + gap + 1,
        (ADVANCE + gap + 1) * 2,
        width - ADVANCE,
    ];
    assert_eq!(laid.glyphs()[..4], expected);
}

#[test]
fn a_no_break_space_grows_under_justify() {
    let laid = Laid::new("<div style='width:100px;text-align:justify'>a\u{a0}b dddddddddd</div>");
    let right = px(100) - ADVANCE;

    assert_eq!(laid.glyphs()[..2], [0, right]);
}

#[test]
fn a_no_break_space_is_never_collapsed_or_trimmed() {
    let laid = Laid::new("<div>\u{a0}\u{a0}a \u{a0}</div>");

    assert_eq!(laid.widths(), vec![5 * ADVANCE]);
}

#[test]
fn a_no_break_space_keeps_its_neighbours_on_one_line() {
    let bodies = [
        "aaaa\u{a0}bbbb",
        "aaaa&nbsp;<b>bbbb</b>",
        "aaaa<b>&nbsp;bbbb</b>",
        "aaaa&nbsp;<span style='display:inline-block;width:40px;height:5px'></span>",
        "aaaa<b>bbbb</b>",
    ];
    for body in bodies {
        let laid = Laid::new(&format!("<div id=d style='width:47px'>{body}</div>"));

        assert_eq!(laid.height("d"), LINE, "{body}");
    }
}

#[test]
fn a_line_still_breaks_at_a_space_and_after_a_hyphen() {
    let bodies = ["aaaa bbbb", "aaaa-bbbb", "aaaa-<b>bbbb</b>"];
    for body in bodies {
        let laid = Laid::new(&format!("<div id=d style='width:47px'>{body}</div>"));

        assert_eq!(laid.height("d"), 2 * LINE, "{body}");
    }
}

#[test]
fn of_spaces_that_meet_across_elements_the_first_is_kept() {
    let laid = Laid::new("<div>a<b style='letter-spacing:10px'> </b> c</div>");

    assert_eq!(laid.glyphs().last(), Some(&(2 * ADVANCE + px(10))));
}

/// Records every style it is asked to measure "a" under.
#[derive(Clone, Default)]
struct Recording(Arc<Mutex<Vec<ComputedText>>>);

impl TextMeasurer for Recording {
    fn measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError> {
        if run.as_str() == "a" {
            self.0.lock().unwrap().push(style.clone());
        }
        MonospaceMetrics::new().measure(run, style)
    }
}

#[test]
fn the_measurer_is_asked_for_the_computed_family_weight_style_and_size() {
    let recording = Recording::default();

    let _ = Laid::with(
        recording.clone(),
        "<div style='font-style:italic;font-weight:700;font-size:20px;\
         font-family:Georgia, serif'>a</div>",
    );

    let style = recording
        .0
        .lock()
        .unwrap()
        .first()
        .cloned()
        .expect("the text was measured");
    assert_eq!(style.font_size(), Au::from_whole_px(20).unwrap());
    assert_eq!(style.font_weight().to_string(), "bold");
    assert_eq!(style.font_style().to_string(), "italic");
    assert_eq!(style.font_family().to_string(), "Georgia, serif");
}
