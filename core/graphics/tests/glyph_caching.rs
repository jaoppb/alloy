//! [`TtfParserProvider`] rasterizes each glyph once (#235). The face is built
//! in memory, see `support`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod support;

use graphics::{
    Au, FontId, FontProvider, FontSize, GlyphBitmap, GlyphId, GraphicsError, TtfParserProvider,
};

const FONT: FontId = FontId::new(1);
const OTHER_FONT: FontId = FontId::new(2);
const NARROW: GlyphId = GlyphId::new(1);
const WIDE: GlyphId = GlyphId::new(2);

const fn size(pixels: i32) -> FontSize {
    FontSize::new(Au::from_whole_px(pixels).unwrap())
}

fn provider() -> TtfParserProvider {
    TtfParserProvider::new()
        .with_face(FONT, support::face(&[300, 600]))
        .unwrap()
}

#[test]
fn the_same_glyph_is_rasterized_once() {
    let fonts = provider();
    let first = fonts.rasterize(FONT, NARROW, size(32)).unwrap();
    assert!(!first.is_empty(), "the test face must draw something");
    assert_eq!(fonts.rasterized_glyphs(), 1);

    let second = fonts.rasterize(FONT, NARROW, size(32)).unwrap();

    assert_eq!(second, first);
    assert_eq!(fonts.rasterized_glyphs(), 1);
}

#[test]
fn distinct_glyphs_and_faces_do_not_share_bitmaps() {
    let fonts = provider()
        .with_face(OTHER_FONT, support::face(&[300, 600]))
        .unwrap();
    let narrow = fonts.rasterize(FONT, NARROW, size(32)).unwrap();
    let wide = fonts.rasterize(FONT, WIDE, size(32)).unwrap();
    let small = fonts.rasterize(OTHER_FONT, NARROW, size(16)).unwrap();

    assert!(wide.width() > narrow.width());
    assert!(narrow.width() > small.width());
    assert_eq!(fonts.rasterized_glyphs(), 3);
}

#[test]
fn a_glyph_without_an_outline_is_cached_too() {
    let fonts = provider();
    for _ in 0..2 {
        assert_eq!(
            fonts.rasterize(FONT, GlyphId::NOTDEF, size(32)).unwrap(),
            GlyphBitmap::empty()
        );
    }
    assert_eq!(fonts.rasterized_glyphs(), 1);
}

#[test]
fn registering_an_id_again_drops_the_bitmaps_of_the_old_face() {
    let fonts = provider();
    let old = fonts.rasterize(FONT, NARROW, size(32)).unwrap();

    let fonts = fonts.with_face(FONT, support::face(&[600])).unwrap();

    assert!(fonts.rasterize(FONT, NARROW, size(32)).unwrap().width() > old.width());
}

#[test]
fn registering_an_id_again_drops_the_bounds_of_the_old_face() {
    let fonts = provider();
    let old = fonts.glyph_bounds(FONT, NARROW, size(32)).unwrap().unwrap();

    let fonts = fonts.with_face(FONT, support::face(&[600])).unwrap();

    let new = fonts.glyph_bounds(FONT, NARROW, size(32)).unwrap().unwrap();
    assert!(new.size().width() > old.size().width());
}

#[test]
fn an_unregistered_font_stays_unavailable() {
    assert_eq!(
        provider().rasterize(OTHER_FONT, NARROW, size(32)),
        Err(GraphicsError::FontUnavailable { font: OTHER_FONT })
    );
}
