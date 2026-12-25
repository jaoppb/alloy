//! How a replaced element gets its size (issue #83): the `width` / `height`
//! attributes as presentational hints (WHATWG HTML §15.4.3), with an author
//! declaration winning over them; the natural size of a loaded resource,
//! reached through the [`css::NaturalSizes`] port (CSS 2.1 §10.3.2, §10.6.2);
//! the attribute ratio before it loads; and the size it gets with neither.
//!
//! Text is measured with [`css::BlockLayout::monospace`]: `0.6 * 16px` per
//! glyph and `1.2 * 16px` per line.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use css::{
    BlockLayout, CascadeResolver, Display, DomSnapshot, IntrinsicSize, LayoutBox, LayoutBoxTree,
    LayoutEngine, NaturalSize, NaturalSizes, ReplacedResource, SnapshotId, StyledTree, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::Au;

/// The resources a test has "loaded", keyed by the element's tag: the first
/// element with that tag gets it, every other replaced element is
/// [`ReplacedResource::Unavailable`].
#[derive(Default)]
struct Resources {
    by_tag: BTreeMap<&'static str, ReplacedResource>,
}

impl Resources {
    fn with(mut self, tag: &'static str, resource: ReplacedResource) -> Self {
        self.by_tag.insert(tag, resource);
        self
    }

    fn resolved(self, dom: &DomSnapshot) -> Resolved {
        let by_node = self
            .by_tag
            .into_iter()
            .filter_map(|(tag, resource)| first_tagged(dom, tag).map(|node| (node, resource)))
            .collect();
        Resolved { by_node }
    }
}

struct Resolved {
    by_node: BTreeMap<SnapshotId, ReplacedResource>,
}

impl NaturalSizes for Resolved {
    fn resource_of(&self, node: SnapshotId) -> ReplacedResource {
        self.by_node
            .get(&node)
            .copied()
            .unwrap_or(ReplacedResource::Unavailable)
    }
}

fn first_tagged(dom: &DomSnapshot, tag: &str) -> Option<SnapshotId> {
    dom.nodes_in_document_order()
        .find(|&node| dom.node(node).and_then(css::NodeRef::tag_str) == Some(tag))
}

fn loaded(width: u32, height: u32) -> ReplacedResource {
    ReplacedResource::Loaded(NaturalSize::from_pixels(width, height).unwrap())
}

struct Laid {
    dom: DomSnapshot,
    styled: StyledTree,
    boxes: LayoutBoxTree,
}

impl Laid {
    /// `body` (no UA body margin) laid out at an 800px viewport, with no
    /// resource loaded.
    fn body(body: &str) -> Self {
        Self::with_resources(body, Resources::default())
    }

    /// `body` laid out with `resources` behind the [`NaturalSizes`] port.
    fn with_resources(body: &str, resources: Resources) -> Self {
        let markup = format!(
            "<!doctype html><html><head><style>body {{ margin: 0 }}</style></head><body>{body}</body></html>"
        );
        let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
        let dom = snapshot(&tree, tree.document());
        let sheets = collect_style_sheets(&dom);
        let styled = UaCascade::new()
            .resolve(&dom, &sheets)
            .expect("the cascade resolves");
        let viewport = ViewportConstraints::new(px(800), px(600));
        let boxes = BlockLayout::monospace()
            .with_natural_sizes(resources.resolved(&dom))
            .layout(&styled, &viewport)
            .expect("layout succeeds");
        Self { dom, styled, boxes }
    }

    fn tagged(&self, tag: &str) -> SnapshotId {
        first_tagged(&self.dom, tag).unwrap_or_else(|| panic!("no <{tag}>"))
    }

    fn display_of(&self, tag: &str) -> Display {
        self.styled
            .node(self.tagged(tag))
            .expect("styled")
            .style()
            .display()
    }

    fn marker_of(&self, tag: &str) -> IntrinsicSize {
        self.box_of(tag).intrinsic_size()
    }

    /// The single fragment of the text node `text`.
    fn text(&self, text: &str) -> &LayoutBox {
        let node = self
            .dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(css::NodeRef::text) == Some(text))
            .unwrap_or_else(|| panic!("no text node \"{text}\""));
        let fragments: Vec<&LayoutBox> = self.boxes.fragments_of(node).collect();
        assert_eq!(fragments.len(), 1, "\"{text}\" fits on one line");
        fragments[0]
    }

    /// The one fragment of the first `<tag>`.
    fn box_of(&self, tag: &str) -> &LayoutBox {
        let fragments: Vec<&LayoutBox> = self.boxes.fragments_of(self.tagged(tag)).collect();
        assert_eq!(fragments.len(), 1, "<{tag}> is one box");
        fragments[0]
    }

    /// The content-box size of the first `<tag>`, in whole pixels.
    fn content_px(&self, tag: &str) -> (i32, i32) {
        let size = self.box_of(tag).content().size();
        (whole_px(size.width()), whole_px(size.height()))
    }
}

const fn px(value: i32) -> Au {
    Au::from_whole_px(value).unwrap()
}

const fn whole_px(value: Au) -> i32 {
    value.raw().checked_div(px(1).raw()).unwrap()
}

/// Every replaced element the dimension attributes map to `width` / `height`
/// on (HTML §15.4.3) — not `<canvas>`, whose attributes are its bitmap.
const DIMENSIONED: [&str; 5] = ["img", "video", "iframe", "object", "embed"];

#[test]
fn the_width_and_height_attributes_size_every_replaced_element() {
    for tag in DIMENSIONED {
        let laid = Laid::body(&format!("<{tag} width=100 height=50></{tag}>"));
        assert_eq!(laid.content_px(tag), (100, 50), "<{tag}>");
    }
}

#[test]
fn an_author_declaration_beats_the_dimension_attributes() {
    let laid = Laid::body("<img width=100 height=50 style='width:30px;height:10px'>");
    assert_eq!(laid.content_px("img"), (30, 10));
}

#[test]
fn a_percentage_dimension_attribute_resolves_against_the_containing_block() {
    let laid = Laid::body("<div style='width:200px'><img width='50%' height=10></div>");
    assert_eq!(laid.content_px("img"), (100, 10));
}

#[test]
fn a_dimension_attribute_on_a_non_replaced_element_is_ignored() {
    let laid = Laid::body("<div width=100 height=50>x</div>");
    let size = laid.box_of("div").content().size();
    assert_eq!(whole_px(size.width()), 800, "a div still fills its line");
}

// ---- the natural size (CSS 2.1 §10.3.2, §10.6.2) -------------------------

#[test]
fn a_loaded_image_with_no_size_from_css_takes_its_natural_size() {
    let laid = Laid::with_resources("<img>", Resources::default().with("img", loaded(40, 20)));
    assert_eq!(laid.content_px("img"), (40, 20));
}

#[test]
fn a_css_width_alone_scales_the_height_by_the_natural_ratio() {
    let laid = Laid::with_resources(
        "<img style='width:80px'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(laid.content_px("img"), (80, 40));
}

#[test]
fn a_css_height_alone_scales_the_width_by_the_natural_ratio() {
    let laid = Laid::with_resources(
        "<img style='height:10px'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(laid.content_px("img"), (20, 10));
}

#[test]
fn both_css_axes_stretch_the_image_whatever_its_ratio() {
    let laid = Laid::with_resources(
        "<img style='width:10px;height:10px'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(laid.content_px("img"), (10, 10));
}

#[test]
fn a_block_level_image_takes_its_natural_width_not_its_containing_blocks() {
    let laid = Laid::with_resources(
        "<img style='display:block'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(laid.content_px("img"), (40, 20));
}

// ---- before the resource arrives ------------------------------------------

#[test]
fn the_attribute_ratio_sizes_an_image_that_is_still_loading() {
    let laid = Laid::with_resources(
        "<img width=100 height=50 style='width:40px;height:auto'>",
        Resources::default().with("img", ReplacedResource::Loading),
    );
    assert_eq!(laid.content_px("img"), (40, 20));
}

#[test]
fn the_natural_ratio_beats_the_attribute_ratio_once_loaded() {
    let laid = Laid::with_resources(
        "<img width=100 height=50 style='width:40px;height:auto'>",
        Resources::default().with("img", loaded(30, 30)),
    );
    assert_eq!(laid.content_px("img"), (40, 40));
}

#[test]
fn an_unsized_image_that_is_loading_or_unavailable_is_empty() {
    let loading = Laid::with_resources(
        "<img>",
        Resources::default().with("img", ReplacedResource::Loading),
    );
    assert_eq!(loading.content_px("img"), (0, 0));
    let unavailable = Laid::body("<img>");
    assert_eq!(unavailable.content_px("img"), (0, 0));
}

#[test]
fn an_unsized_embedded_element_gets_the_default_object_size() {
    for tag in ["video", "canvas", "iframe", "object", "embed"] {
        let laid = Laid::body(&format!("<{tag}></{tag}>"));
        assert_eq!(laid.content_px(tag), (300, 150), "<{tag}>");
    }
}

// ---- an inline replaced element is an atomic inline (CSS 2.1 §9.2.2) -----

#[test]
fn an_inline_image_is_an_atomic_inline_on_its_neighbours_line() {
    let laid = Laid::body("aa<img width=10 height=10>bb");
    assert_eq!(laid.display_of("img"), Display::Inline, "no UA stopgap");
    assert_eq!(laid.content_px("img"), (10, 10));
    let before = laid.text("aa").content();
    let after = laid.text("bb").content();
    assert_eq!(before.min_y(), after.min_y(), "one line box");
    assert!(
        after.min_x() >= before.max_x().saturating_add(px(10)),
        "the 10px image sits between them"
    );
}

#[test]
fn a_block_inside_an_inline_replaced_element_does_not_split_the_line() {
    let laid = Laid::body("aa<video width=40 height=20>x<div>fallback</div>y</video>bb");
    assert_eq!(laid.content_px("video"), (40, 20));
    let before = laid.text("aa").content();
    let after = laid.text("bb").content();
    assert_eq!(
        before.min_y(),
        after.min_y(),
        "the fallback block splits nothing"
    );
}

// ---- what layout reports about the resource -------------------------------

#[test]
fn a_loaded_image_reports_its_natural_size() {
    let laid = Laid::with_resources(
        "<img style='width:80px'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    let natural = NaturalSize::from_pixels(40, 20).unwrap();
    assert_eq!(laid.marker_of("img"), IntrinsicSize::Natural(natural));
}

#[test]
fn a_loading_image_is_pending_until_both_axes_are_pinned() {
    let resources = || Resources::default().with("img", ReplacedResource::Loading);
    let unpinned = Laid::with_resources("<img style='width:20px'>", resources());
    assert_eq!(unpinned.marker_of("img"), IntrinsicSize::Pending);
    let pinned = Laid::with_resources("<img width=20 height=10>", resources());
    assert_eq!(pinned.marker_of("img"), IntrinsicSize::Resolved);
}

#[test]
fn an_unavailable_image_is_resolved_its_size_will_not_change() {
    let laid = Laid::body("<img>");
    assert_eq!(laid.marker_of("img"), IntrinsicSize::Resolved);
}

// ---- `alt` text (WHATWG HTML §15.4.2) -------------------------------------

impl Laid {
    /// Every fragment of the first `<tag>`: its box first, then the lines of
    /// any text it lays out itself.
    fn fragments(&self, tag: &str) -> Vec<&LayoutBox> {
        self.boxes.fragments_of(self.tagged(tag)).collect()
    }

    /// The text the first `<tag>` draws itself, line by line.
    fn own_text(&self, tag: &str) -> Vec<String> {
        self.fragments(tag)
            .iter()
            .filter_map(|fragment| fragment.text())
            .map(|text| text.as_str().to_owned())
            .collect()
    }
}

#[test]
fn an_unavailable_image_shows_its_alt_text_in_a_box_that_fits_it() {
    let laid = Laid::body("<img alt='hello world'>");
    assert_eq!(laid.own_text("img"), ["hello world"]);
    let own = laid.fragments("img")[0].content().size();
    // 11 glyphs at 0.6 × 16px, one 1.2 × 16px line.
    assert_eq!(own.width(), Au::from_raw(px(1).raw() * 96 / 10 * 11));
    assert_eq!(own.height(), Au::from_raw(px(1).raw() * 192 / 10));
}

#[test]
fn a_sized_unavailable_image_keeps_its_size_and_shows_its_alt_inside() {
    let laid = Laid::body("<img width=100 height=50 alt='hi'>");
    assert_eq!(laid.own_text("img"), ["hi"]);
    let own = laid.fragments("img")[0].content().size();
    assert_eq!((whole_px(own.width()), whole_px(own.height())), (100, 50));
}

#[test]
fn an_empty_alt_shows_nothing() {
    let laid = Laid::body("<img alt=''>");
    assert!(laid.own_text("img").is_empty());
    assert_eq!(laid.content_px("img"), (0, 0));
}

#[test]
fn a_loaded_image_never_shows_its_alt_text() {
    let laid = Laid::with_resources(
        "<img alt='hello'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert!(laid.own_text("img").is_empty());
    assert_eq!(laid.content_px("img"), (40, 20));
}

#[test]
fn a_loading_image_shows_no_alt_text_yet() {
    let laid = Laid::with_resources(
        "<img alt='hello'>",
        Resources::default().with("img", ReplacedResource::Loading),
    );
    assert!(laid.own_text("img").is_empty());
    assert_eq!(laid.content_px("img"), (0, 0));
}

#[test]
fn an_alt_text_sits_on_its_neighbours_line() {
    let laid = Laid::body("aa<img alt='hi'>bb");
    let before = laid.text("aa").content();
    let after = laid.text("bb").content();
    assert_eq!(before.min_y(), after.min_y(), "one line box");
    let alt = laid.fragments("img")[0].content();
    assert!(alt.min_x() >= before.max_x() && after.min_x() >= alt.max_x());
}

#[test]
fn every_fragment_of_an_image_showing_its_alt_is_resolved() {
    let laid = Laid::body("<img alt='hello world'>");
    let markers: Vec<IntrinsicSize> = laid
        .fragments("img")
        .iter()
        .map(|fragment| fragment.intrinsic_size())
        .collect();
    assert!(markers.len() > 1, "a box and its text line");
    assert!(
        markers
            .iter()
            .all(|marker| *marker == IntrinsicSize::Resolved)
    );
}

#[test]
fn a_dimension_attribute_reads_the_same_with_or_without_px() {
    let resources = || Resources::default().with("img", ReplacedResource::Loading);
    let style = "style='width:40px;height:auto'";
    let bare = Laid::with_resources(&format!("<img width=100 height=50 {style}>"), resources());
    let suffixed = Laid::with_resources(
        &format!("<img width=100px height=50px {style}>"),
        resources(),
    );
    assert_eq!(bare.content_px("img"), (40, 20));
    assert_eq!(suffixed.content_px("img"), (40, 20));
    assert_eq!(
        Laid::body("<img width=100px height=50px>").content_px("img"),
        (100, 50)
    );
}

// ---- `<canvas>`: its attributes are its bitmap, its natural size ----------

#[test]
fn a_canvas_scales_its_bitmap_when_css_sets_one_axis() {
    let laid = Laid::body("<canvas width=800 height=400 style='width:400px'></canvas>");
    assert_eq!(laid.content_px("canvas"), (400, 200));
    let tall = Laid::body("<canvas width=800 height=400 style='height:100px'></canvas>");
    assert_eq!(tall.content_px("canvas"), (200, 100));
}

#[test]
fn a_canvas_without_attributes_is_a_300_by_150_bitmap() {
    let laid = Laid::body("<canvas style='width:600px'></canvas>");
    assert_eq!(laid.content_px("canvas"), (600, 300));
}

#[test]
fn a_canvas_reads_its_attributes_as_non_negative_integers() {
    let laid = Laid::body("<canvas width='+400' height='-0'></canvas>");
    assert_eq!(laid.content_px("canvas"), (400, 0));
}

#[test]
fn the_attribute_ratio_sizes_a_video_before_it_loads() {
    let laid = Laid::body("<video width=100 height=50 style='width:40px;height:auto'></video>");
    assert_eq!(laid.content_px("video"), (40, 20));
}

#[test]
fn box_sizing_border_box_scales_replaced_content_inside_padding_and_border() {
    let laid = Laid::with_resources(
        "<img style='box-sizing:border-box;width:100px;padding:10px;border:5px solid'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(laid.content_px("img"), (70, 35));
}

#[test]
fn an_author_stylesheet_rule_beats_presentational_dimension_attributes() {
    let laid = Laid::body("<style>* { width: 30px }</style><img width=100 height=50>");
    assert_eq!(laid.content_px("img"), (30, 50));
}

#[test]
fn a_percentage_width_attribute_gives_no_attribute_ratio() {
    let laid = Laid::with_resources(
        "<img width='50%' height=20 style='width:40px;height:auto'>",
        Resources::default().with("img", ReplacedResource::Loading),
    );
    assert_eq!(laid.content_px("img"), (40, 0));
}

#[test]
fn css_percentage_and_em_widths_scale_a_loaded_image_by_its_natural_ratio() {
    let pct = Laid::with_resources(
        "<div style='width:400px'><img style='width:50%'></div>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(pct.content_px("img"), (200, 100));

    let em = Laid::with_resources(
        "<img style='width:5em'>",
        Resources::default().with("img", loaded(40, 20)),
    );
    assert_eq!(em.content_px("img"), (80, 40));
}

#[test]
fn svg_takes_default_object_size_and_css_dimension_attributes() {
    assert_eq!(Laid::body("<svg></svg>").content_px("svg"), (300, 150));
    assert_eq!(
        Laid::body("<svg width=100 height=50></svg>").content_px("svg"),
        (100, 50)
    );
    assert_eq!(
        Laid::body("<svg width='10em' height='5em'></svg>").content_px("svg"),
        (160, 80)
    );
}

#[test]
fn a_canvas_handles_fractional_negative_overflow_and_zero_attributes() {
    let invalid = Laid::body("<canvas width='100.5' height='-5'></canvas>");
    assert_eq!(invalid.content_px("canvas"), (100, 150));

    let overflow = Laid::body("<canvas width='99999999999'></canvas>");
    assert_eq!(overflow.content_px("canvas"), (300, 150));

    let zero = Laid::body("<canvas width=0 height=0 style='width:100px'></canvas>");
    assert_eq!(zero.content_px("canvas"), (100, 0));
}

#[test]
fn alt_text_handles_block_display_line_wrapping_and_whitespace() {
    let block = Laid::body("<img alt='hello' style='display:block'>");
    assert_eq!(block.own_text("img"), ["hello"]);
    assert_eq!(
        whole_px(block.fragments("img")[0].content().size().width()),
        800
    );

    let wrapped = Laid::body("<img alt='hello world' style='width:60px'>");
    assert_eq!(wrapped.own_text("img"), ["hello", "world"]);

    let spaces = Laid::body("<img alt='   '>");
    assert!(spaces.own_text("img").is_empty());
    assert_eq!(spaces.content_px("img"), (0, 0));
}

#[test]
fn a_replaced_box_records_no_fallback_children_in_its_fragment() {
    let laid = Laid::body("<video width=40 height=20><div>fallback</div></video>");
    assert!(laid.box_of("video").children().is_empty());
}

#[test]
fn natural_sizes_port_accepts_borrowed_and_arc_adapters() {
    let markup = "<!doctype html><html><body><img></body></html>";
    let tree = dom::parse(markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let sheets = collect_style_sheets(&dom);
    let styled = UaCascade::new().resolve(&dom, &sheets).unwrap();
    let viewport = ViewportConstraints::new(px(800), px(600));
    let resolved = Resources::default()
        .with("img", loaded(32, 16))
        .resolved(&dom);

    let borrowed = BlockLayout::monospace()
        .with_natural_sizes(&resolved)
        .layout(&styled, &viewport)
        .unwrap();
    let shared = std::sync::Arc::new(resolved);
    let arced = BlockLayout::monospace()
        .with_natural_sizes(shared)
        .layout(&styled, &viewport)
        .unwrap();

    let img = first_tagged(&dom, "img").unwrap();
    assert_eq!(
        borrowed.fragments_of(img).next().unwrap().content().size(),
        arced.fragments_of(img).next().unwrap().content().size()
    );
}

// ---- replaced flex items (issue #441) ----------------------------------------

fn flex_image(style: &str, image: &str) -> Laid {
    let body = format!("<div style=\"display:flex;{style}\"><img style=\"{image}\"></div>");
    let resources = Resources::default().with("img", loaded(200, 100));
    Laid::with_resources(&body, resources)
}

#[test]
fn an_image_item_takes_its_natural_size() {
    let laid = flex_image("align-items:flex-start", "");

    assert_eq!(laid.content_px("img"), (200, 100));
}

#[test]
fn a_shrunk_image_item_keeps_its_ratio() {
    let laid = flex_image("width:100px;align-items:flex-start", "min-width:0");

    assert_eq!(laid.content_px("img"), (100, 50));
}

#[test]
fn an_image_item_does_not_shrink_below_its_natural_width() {
    let laid = flex_image("width:100px;align-items:flex-start", "");

    assert_eq!(laid.content_px("img"), (200, 100));
}

#[test]
fn an_image_item_stretches_to_the_line_like_any_item() {
    let laid = flex_image("height:300px", "");

    assert_eq!(laid.content_px("img"), (200, 300));
}

#[test]
fn a_column_image_item_follows_its_alignment() {
    let start = flex_image(
        "flex-direction:column;align-items:flex-start;width:400px",
        "",
    );
    let stretched = flex_image("flex-direction:column;width:400px", "");

    assert_eq!(start.content_px("img"), (200, 100));
    assert_eq!(stretched.content_px("img"), (400, 200));
}

#[test]
fn an_item_holding_an_image_is_as_wide_as_the_image() {
    let resources = Resources::default().with("img", loaded(200, 100));
    let laid = Laid::with_resources(
        "<div style=display:flex><div><img></div><section></section></div>",
        resources,
    );

    assert_eq!(laid.content_px("img"), (200, 100));
    assert_eq!(laid.box_of("section").content().min_x(), px(200));
}

#[test]
fn an_image_wider_than_its_row_shrinks_to_it() {
    let laid = flex_image("width:100px;align-items:flex-start", "width:400px");

    assert_eq!(laid.content_px("img").0, 200);
}

#[test]
fn a_percentage_width_image_keeps_its_natural_size_as_its_minimum() {
    let body = "<div style=\"display:flex;width:300px;align-items:flex-start\">\
                <img style=\"width:50%\"><div style=\"width:600px;min-width:600px\"></div></div>";
    let laid = Laid::with_resources(body, Resources::default().with("img", loaded(30, 20)));

    assert_eq!(laid.content_px("img").0, 30);
}

#[test]
fn a_column_image_item_shrinks_past_its_declared_height_to_its_natural_one() {
    let body = "<div style=\"display:flex;flex-direction:column;height:60px;align-items:flex-start\">\
                <img style=\"height:120px\"></div>";
    let laid = Laid::with_resources(body, Resources::default().with("img", loaded(30, 20)));

    assert_eq!(laid.content_px("img").1, 60);
}

// ---- min / max constraints (CSS 2.2 §10.4) -------------------------------

/// A 400×200 image under `style`.
fn constrained(style: &str) -> (i32, i32) {
    Laid::with_resources(
        &format!("<img style='{style}'>"),
        Resources::default().with("img", loaded(400, 200)),
    )
    .content_px("img")
}

#[test]
fn an_auto_sized_image_keeps_its_ratio_inside_its_constraints() {
    for (style, expected) in [
        ("max-width:100px", (100, 50)),
        ("max-height:50px", (100, 50)),
        ("max-width:100px;max-height:10px", (20, 10)),
        ("max-width:40px;max-height:100px", (40, 20)),
        ("min-width:800px", (800, 400)),
        ("min-width:800px;min-height:600px", (1200, 600)),
        ("min-height:300px", (600, 300)),
        ("max-width:100px;min-height:150px", (100, 150)),
        ("min-width:500px;max-height:100px", (500, 100)),
    ] {
        assert_eq!(constrained(style), expected, "{style}");
    }
}

#[test]
fn a_percentage_max_width_shrinks_an_image_into_its_column() {
    let laid = Laid::with_resources(
        "<div style='width:100px'><img style='max-width:100%'></div>",
        Resources::default().with("img", loaded(400, 200)),
    );
    assert_eq!(laid.content_px("img"), (100, 50));
}

#[test]
fn the_axis_following_a_declared_one_follows_its_clamped_size() {
    assert_eq!(constrained("width:300px;max-width:100px"), (100, 50));
    assert_eq!(constrained("height:100px;max-height:20px"), (40, 20));
    assert_eq!(
        constrained("width:300px;height:30px;max-width:100px"),
        (100, 30)
    );
}

#[test]
fn auto_margins_centre_a_block_image_but_not_an_inline_one() {
    let left = |style: &str| {
        let laid = Laid::with_resources(
            &format!("<img style='{style}'>"),
            Resources::default().with("img", loaded(400, 200)),
        );
        whole_px(laid.box_of("img").content().min_x())
    };
    assert_eq!(left("display:block;margin:0 auto"), 200);
    assert_eq!(left("margin:0 auto"), 0);
}

#[test]
fn a_percentage_max_width_leaves_an_image_item_its_automatic_minimum() {
    let body = "<div style=\"display:flex;width:300px;align-items:flex-start\">\
                <img style=\"max-width:100%\"><div style=\"width:600px\"></div></div>";
    let laid = Laid::with_resources(body, Resources::default().with("img", loaded(120, 40)));

    assert_eq!(laid.content_px("img"), (120, 40));
}

#[test]
fn flex_one_sizes_a_canvas_in_an_auto_column_by_its_ratio_not_its_height() {
    let body = "<div style=\"display:flex;flex-direction:column;align-items:flex-start\">\
                <canvas width=60 height=30 style=\"flex:1;width:120px;height:50px\"></canvas></div>";
    let laid = Laid::with_resources(body, Resources::default());

    assert_eq!(laid.content_px("canvas"), (120, 60));
}

#[test]
fn an_item_holding_a_percentage_width_image_shrinks_below_the_image() {
    let body = "<div style=\"display:flex;width:60px\">\
                <section><img style=\"display:block;width:100%\"></section></div>";
    let laid = Laid::with_resources(body, Resources::default().with("img", loaded(200, 100)));

    assert_eq!(laid.content_px("img"), (60, 30));
}
