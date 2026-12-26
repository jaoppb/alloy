//! `DrawText` rasterizes only the glyphs that reach the surface and the clip
//! (#436).

#![cfg(feature = "software-backend")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod support;

use std::sync::{Arc, Mutex};

use graphics::conformance::run_glyph_bounds_check;
use graphics::{
    Au, Color, DisplayListBuilder, FaceMetrics, FontId, FontProvider, FontRequest, FontSize,
    Framebuffer, GlyphBitmap, GlyphId, GlyphInstance, GlyphRun, GraphicsError, Point, Px, PxRect,
    Rect, RenderBackend, Size, SoftwareCpuBackend, SurfaceSize, SyntheticFontProvider,
    TtfParserProvider,
};

const FONT: FontId = FontId::new(1);
const GLYPH: GlyphId = GlyphId::new(1);
/// The synthetic block at 20px: 12×14, its top 16px above the baseline.
const GLYPH_WIDTH: i32 = 12;
const GLYPH_HEIGHT: i32 = 14;
const ASCENT: i32 = 16;
const SURFACE: i32 = 100;

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

/// The synthetic provider, recording every glyph it is asked to rasterize.
struct Counting {
    inner: SyntheticFontProvider,
    rasterized: Mutex<Vec<GlyphId>>,
}

impl Counting {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: SyntheticFontProvider::new(),
            rasterized: Mutex::default(),
        })
    }

    fn calls(&self) -> usize {
        self.rasterized.lock().unwrap().len()
    }
}

impl FontProvider for Counting {
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError> {
        self.inner.face(request)
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        self.inner.face_for_char(request, character)
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        self.inner.rasterize_within(font, glyph, size, area)
    }

    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        self.rasterized.lock().unwrap().push(glyph);
        self.inner.rasterize(font, glyph, size)
    }

    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        self.inner.glyph_bounds(font, glyph, size)
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        self.inner.metrics(font, size)
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        self.inner.glyph_for_char(font, character)
    }

    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        self.inner.advance(font, glyph, size)
    }
}

const fn px(pixels: i32) -> FontSize {
    FontSize::new(Au::from_whole_px(pixels).unwrap())
}

/// Draws one glyph whose mask has its top-left corner at each of `corners`.
fn draw(fonts: &Arc<Counting>, clip: Option<PxRect>, corners: &[(i32, i32)]) -> Framebuffer {
    let mut run = GlyphRun::new();
    for &(left, top) in corners {
        run.push(GlyphInstance::new(
            GLYPH,
            Point::new(au(left), au(top + ASCENT)),
        ));
    }
    let mut builder = DisplayListBuilder::new();
    if let Some(region) = clip {
        builder.push_clip(region).unwrap();
    }
    builder.draw_text(run, Color::BLACK, FONT, px(20)).unwrap();
    if clip.is_some() {
        builder.pop_clip().unwrap();
    }
    let list = builder.build().unwrap();
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(fonts));
    let side = u32::try_from(SURFACE).unwrap();
    backend
        .begin_frame(SurfaceSize::new(side, side).unwrap())
        .unwrap();
    backend.submit(&list).unwrap();
    backend.end_frame().unwrap();
    backend.read_back().unwrap()
}

fn ink(frame: &Framebuffer) -> usize {
    (0..frame.height())
        .flat_map(|row| (0..frame.width()).map(move |column| (column, row)))
        .filter(|&(column, row)| frame.pixel(column, row) != Some(Color::WHITE))
        .count()
}

#[test]
fn a_glyph_outside_the_surface_is_never_rasterized() {
    let fonts = Counting::new();
    // Touching each edge from outside, then far away from it.
    let frame = draw(
        &fonts,
        None,
        &[
            (-GLYPH_WIDTH, 40),
            (SURFACE, 40),
            (40, -GLYPH_HEIGHT),
            (40, SURFACE),
            (40, 100_000),
        ],
    );

    assert_eq!(fonts.calls(), 0);
    assert_eq!(ink(&frame), 0);
}

#[test]
fn a_glyph_partly_inside_the_surface_is_drawn_on_every_edge() {
    let cases = [
        ((1 - GLYPH_WIDTH, 40), GLYPH_HEIGHT),
        ((SURFACE - 1, 40), GLYPH_HEIGHT),
        ((40, 1 - GLYPH_HEIGHT), GLYPH_WIDTH),
        ((40, SURFACE - 1), GLYPH_WIDTH),
    ];
    for (corner, visible_pixels) in cases {
        let fonts = Counting::new();

        let frame = draw(&fonts, None, &[corner]);

        assert_eq!(fonts.calls(), 1, "at {corner:?}");
        assert_eq!(
            ink(&frame),
            usize::try_from(visible_pixels).unwrap(),
            "at {corner:?}"
        );
    }
}

#[test]
fn only_the_glyphs_reaching_the_clip_are_rasterized() {
    let fonts = Counting::new();
    let clip = PxRect::new(Px::new(20.0), Px::new(20.0), Px::new(30.0), Px::new(30.0));

    // Inside the surface but outside the clip, then straddling its corner.
    let frame = draw(&fonts, Some(clip), &[(70, 70), (20 - GLYPH_WIDTH, 20)]);
    assert_eq!(fonts.calls(), 0);
    assert_eq!(ink(&frame), 0);

    let frame = draw(&fonts, Some(clip), &[(15, 10)]);
    assert_eq!(fonts.calls(), 1);
    assert_eq!(ink(&frame), 7 * 4);
}

/// Every provider's bounds are exactly the rectangle of the bitmap it returns.
fn assert_bounds_match(fonts: &dyn FontProvider, size: FontSize, glyph: GlyphId) {
    let bitmap = fonts.rasterize(FONT, glyph, size).unwrap();
    let expected = (!bitmap.is_empty()).then(|| {
        let width = Au::from_surface_length(bitmap.width()).unwrap();
        let height = Au::from_surface_length(bitmap.height()).unwrap();
        Rect::new(bitmap.bearing(), Size::new(width, height).unwrap())
    });

    assert_eq!(
        fonts.glyph_bounds(FONT, glyph, size),
        Ok(expected),
        "{glyph:?}"
    );
}

#[test]
fn bounds_match_the_rasterized_bitmap() {
    for pixels in [1, 9, 16, 33] {
        let synthetic = SyntheticFontProvider::new();
        let outlines = TtfParserProvider::new()
            .with_face(FONT, support::face(&[1, 300, 599]))
            .unwrap();
        for index in 0..=4 {
            assert_bounds_match(&synthetic, px(pixels), GlyphId::new(index));
            assert_bounds_match(&outlines, px(pixels), GlyphId::new(index));
        }
    }
}

#[test]
fn every_provider_passes_the_bounds_check() {
    let glyphs: Vec<GlyphId> = (0..=4).map(GlyphId::new).collect();
    let synthetic = SyntheticFontProvider::new();
    let outlines = TtfParserProvider::new()
        .with_face(FONT, support::face(&[1, 300, 599]))
        .unwrap();

    run_glyph_bounds_check(&synthetic, FONT, px(16), &glyphs);
    run_glyph_bounds_check(&outlines, FONT, px(16), &glyphs);
    run_glyph_bounds_check(Counting::new().as_ref(), FONT, px(16), &glyphs);
}

#[test]
fn bounds_of_an_unregistered_font_are_refused() {
    let unavailable = Err(GraphicsError::FontUnavailable { font: FONT });
    assert_eq!(
        TtfParserProvider::new().glyph_bounds(FONT, GLYPH, px(16)),
        unavailable
    );
    let other = FontId::new(99);
    assert_eq!(
        SyntheticFontProvider::new().glyph_bounds(other, GLYPH, px(16)),
        Err(GraphicsError::FontUnavailable { font: other })
    );
}

/// The synthetic provider answering `glyph_bounds` with a wrong rectangle.
struct WrongBounds(Option<Rect>);

impl FontProvider for WrongBounds {
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError> {
        SyntheticFontProvider::new().face(request)
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        SyntheticFontProvider::new().face_for_char(request, character)
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        SyntheticFontProvider::new().rasterize_within(font, glyph, size, area)
    }

    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        SyntheticFontProvider::new().rasterize(font, glyph, size)
    }

    fn glyph_bounds(
        &self,
        _: FontId,
        _: GlyphId,
        _: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        Ok(self.0)
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        SyntheticFontProvider::new().metrics(font, size)
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        SyntheticFontProvider::new().glyph_for_char(font, character)
    }

    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        SyntheticFontProvider::new().advance(font, glyph, size)
    }
}

#[test]
#[should_panic(expected = "is None but its bitmap covers")]
fn the_bounds_check_refuses_missing_bounds() {
    run_glyph_bounds_check(&WrongBounds(None), FONT, px(20), &[GLYPH]);
}

#[test]
fn the_bounds_check_refuses_bounds_short_on_any_edge() {
    let exact = Counting::new()
        .glyph_bounds(FONT, GLYPH, px(20))
        .unwrap()
        .unwrap();
    let origin = exact.origin();
    let shifted = |dx: i32, dy: i32| {
        let moved = Point::new(
            origin.horizontal().saturating_add(au(dx)),
            origin.vertical().saturating_add(au(dy)),
        );
        Rect::new(moved, exact.size())
    };
    let size = |dx: i32, dy: i32| {
        let smaller = Size::new(au(GLYPH_WIDTH - dx), au(GLYPH_HEIGHT - dy)).unwrap();
        Rect::new(origin, smaller)
    };

    for short in [shifted(1, 0), shifted(0, 1), size(1, 0), size(0, 1)] {
        let outcome = std::panic::catch_unwind(|| {
            run_glyph_bounds_check(&WrongBounds(Some(short)), FONT, px(20), &[GLYPH]);
        });
        assert!(outcome.is_err(), "{short} was accepted");
    }
}

#[test]
fn the_bounds_check_accepts_larger_bounds() {
    let exact = Counting::new()
        .glyph_bounds(FONT, GLYPH, px(20))
        .unwrap()
        .unwrap();
    let origin = Point::new(
        exact.min_x().saturating_sub(au(1)),
        exact.min_y().saturating_sub(au(1)),
    );
    let size = Size::new(au(GLYPH_WIDTH + 2), au(GLYPH_HEIGHT + 2)).unwrap();

    run_glyph_bounds_check(
        &WrongBounds(Some(Rect::new(origin, size))),
        FONT,
        px(20),
        &[GLYPH],
    );
}

#[test]
#[should_panic(expected = "nothing was checked")]
fn the_bounds_check_refuses_a_run_without_ink() {
    run_glyph_bounds_check(&WrongBounds(None), FONT, px(20), &[]);
}
