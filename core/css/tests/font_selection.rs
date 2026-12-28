//! What layout asks a font provider for, and how a run is split between faces
//! (#57). The provider is a fake: face 1 is normal, face 2 bold, face 3 the
//! only one with `ω`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

use std::sync::{Arc, Mutex};

use css::{ComputedText, FontBackedMeasurer, ShapedRun, TextMeasurer, TextRun};
use graphics::{
    Au, DecorationMetrics, FaceMetrics, FontId, FontProvider, FontRequest, FontSize, GlyphBitmap,
    GlyphId, GraphicsError, Rect,
};

const NORMAL: FontId = FontId::new(1);
const BOLD: FontId = FontId::new(2);
const GREEK: FontId = FontId::new(3);

/// Records what it is asked.
#[derive(Default)]
struct Faces {
    requests: Mutex<Vec<FontRequest>>,
    searched: Mutex<Vec<char>>,
}

impl FontProvider for Faces {
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(if request.weight().get() > 500 {
            BOLD
        } else {
            NORMAL
        })
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        self.searched.lock().unwrap().push(character);
        if character == 'ω' {
            return Ok(GREEK);
        }
        self.face(request)
    }

    fn rasterize(&self, _: FontId, _: GlyphId, _: FontSize) -> Result<GlyphBitmap, GraphicsError> {
        Ok(GlyphBitmap::empty())
    }

    fn rasterize_within(
        &self,
        _: FontId,
        _: GlyphId,
        _: FontSize,
        _: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        Ok(GlyphBitmap::empty())
    }

    fn glyph_bounds(
        &self,
        _: FontId,
        _: GlyphId,
        _: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        Ok(None)
    }

    /// Face 3 is much taller than the others.
    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        let ascent = if font == GREEK {
            Au::from_raw(size.au().raw() * 3)
        } else {
            size.au()
        };
        Ok(FaceMetrics::new(
            ascent,
            Au::ZERO,
            Au::ZERO,
            DecorationMetrics::new(size, None, None),
        ))
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        let has = character.is_ascii_graphic() || (font == GREEK && character == 'ω');
        Ok(if has {
            GlyphId::new(1)
        } else {
            GlyphId::NOTDEF
        })
    }

    fn advance(&self, font: FontId, _: GlyphId, _: FontSize) -> Result<Au, GraphicsError> {
        Ok(Au::from_raw(i32::from(font.get()) * 64))
    }
}

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

fn shared(provider: &Arc<Faces>) -> Arc<dyn FontProvider> {
    let provider: Arc<Faces> = Arc::clone(provider);
    provider
}

fn faces_and_advances(run: &ShapedRun) -> (FontId, Vec<i32>) {
    let advances = run.glyphs().map(|glyph| glyph.advance().raw() / 64);
    (run.font(), advances.collect())
}

#[test]
fn a_run_is_split_where_the_primary_face_lacks_a_character() {
    let provider = Arc::new(Faces::default());
    let measurer = FontBackedMeasurer::new(shared(&provider));

    let shaped = measurer
        .measure(&TextRun::new("aωb"), &ComputedText::new(au(10)))
        .unwrap();

    let runs: Vec<_> = shaped.runs().map(faces_and_advances).collect();
    assert_eq!(
        runs,
        [(NORMAL, vec![1]), (GREEK, vec![3]), (NORMAL, vec![1])]
    );
    assert_eq!(shaped.metrics().ascent(), au(10), "the primary face's line");
}

#[test]
fn a_line_that_starts_in_a_fallback_face_is_as_tall_as_the_primary_one() {
    let measurer = FontBackedMeasurer::new(Arc::new(Faces::default()));

    let shaped = measurer
        .measure(&TextRun::new("ω"), &ComputedText::new(au(10)))
        .unwrap();

    assert_eq!(shaped.metrics().ascent(), au(10));
}

#[test]
fn a_character_no_face_has_keeps_the_primary_advance() {
    let measurer = FontBackedMeasurer::new(Arc::new(Faces::default()));

    let shaped = measurer
        .measure(&TextRun::new("é"), &ComputedText::new(au(10)))
        .unwrap();

    let runs: Vec<_> = shaped.runs().map(faces_and_advances).collect();
    assert_eq!(runs, [(NORMAL, vec![1])]);
    assert_eq!(
        shaped
            .runs()
            .flat_map(ShapedRun::glyphs)
            .next()
            .unwrap()
            .glyph(),
        GlyphId::NOTDEF
    );
}

#[test]
fn white_space_and_invisible_characters_never_search() {
    let provider = Arc::new(Faces::default());
    let measurer = FontBackedMeasurer::new(shared(&provider));

    measurer
        .measure(
            &TextRun::new(" \t\u{a0}\u{2003}\u{200b}\u{ad}\u{fe0f}\u{7}"),
            &ComputedText::new(au(10)),
        )
        .unwrap();

    assert!(provider.searched.lock().unwrap().is_empty());
}

#[test]
fn a_size_past_the_cap_is_measured_at_the_cap() {
    let measurer = FontBackedMeasurer::new(Arc::new(Faces::default()));

    let shaped = measurer
        .measure(&TextRun::new("a"), &ComputedText::new(au(100_000)))
        .unwrap();

    assert_eq!(shaped.metrics().ascent(), au(10_000));
    assert_eq!(shaped.runs().next().unwrap().size(), FontSize::MAXIMUM);
}

mod through_layout {
    use std::sync::Arc;

    use css::{
        BlockLayout, CascadeResolver, FontBackedMeasurer, LayoutBoxTree, LayoutEngine, UaCascade,
        ViewportConstraints, collect_style_sheets, snapshot,
    };
    use graphics::{FaceSlant, FontRequest, FontSize, RequestedFamily};

    use super::{BOLD, Faces, au, shared};

    fn lay_out(provider: &Arc<Faces>, body: &str) -> LayoutBoxTree {
        let markup = format!("<!doctype html><body>{body}</body>");
        let tree = dom::parse(&markup).unwrap().into_tree();
        let dom = snapshot(&tree, tree.document());
        let styled = UaCascade::new()
            .resolve(&dom, &collect_style_sheets(&dom))
            .unwrap();
        let measurer = FontBackedMeasurer::new(shared(provider));
        BlockLayout::new(measurer)
            .layout(&styled, &ViewportConstraints::new(au(400), au(300)))
            .unwrap()
    }

    fn runs(tree: &LayoutBoxTree) -> Vec<(graphics::FontId, FontSize)> {
        tree.boxes_in_document_order()
            .filter_map(css::LayoutBox::text)
            .flat_map(css::FragmentText::runs)
            .map(|run| (run.font(), run.size()))
            .collect()
    }

    fn asked(provider: &Faces, wanted: impl Fn(&FontRequest) -> bool) -> bool {
        provider.requests.lock().unwrap().iter().any(wanted)
    }

    #[test]
    fn weight_style_and_family_reach_the_provider_as_computed() {
        let provider = Arc::new(Faces::default());

        let tree = lay_out(
            &provider,
            "<p style='font-style:italic;font-family:\"My Face\",monospace'><b>x</b></p>",
        );

        assert!(asked(&provider, |request| {
            let named = RequestedFamily::Named(Arc::from("My Face"));
            request.weight().get() == 700
                && request.slant() == FaceSlant::Italic
                && request.families().next() == Some(&named)
                && request.families().count() == 2
        }));
        assert_eq!(runs(&tree), [(BOLD, FontSize::new(au(16)))]);
        let baselines: Vec<_> = tree
            .boxes_in_document_order()
            .filter_map(css::LayoutBox::text)
            .map(css::FragmentText::baseline)
            .collect();
        assert_eq!(baselines, [au(16)], "the fake face's ascent is its size");
    }

    #[test]
    fn a_heading_is_measured_and_placed_larger_than_its_paragraph() {
        let provider = Arc::new(Faces::default());

        let tree = lay_out(
            &provider,
            "<h1>x</h1><p>y</p><p style='font-size:40px'>z</p>",
        );

        let sizes: Vec<FontSize> = runs(&tree).iter().map(|(_, size)| *size).collect();
        assert_eq!(sizes, [32, 16, 40].map(|pixels| FontSize::new(au(pixels))));
    }
}

#[test]
fn an_ignorable_character_the_face_lacks_takes_no_room() {
    let provider = Arc::new(Faces::default());
    let measurer = FontBackedMeasurer::new(shared(&provider));

    for ignorable in ['\u{fe0f}', '\u{200d}', '\u{ad}'] {
        let shaped = measurer
            .measure(
                &TextRun::new(format!("a{ignorable}b")),
                &ComputedText::new(au(10)),
            )
            .unwrap();
        let runs: Vec<_> = shaped.runs().map(faces_and_advances).collect();

        assert_eq!(runs, [(NORMAL, vec![1, 0, 1])], "{ignorable:?}");
    }
}
