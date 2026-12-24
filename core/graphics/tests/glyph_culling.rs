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

use graphics::{
    Au, Color, DisplayListBuilder, FaceMetrics, FontId, FontProvider, Framebuffer, GlyphBitmap,
    GlyphId, GlyphInstance, GlyphRun, GraphicsError, Point, Px, PxRect, Rect, RenderBackend, Size,
    SoftwareCpuBackend, SurfaceSize, SyntheticFontProvider, TtfParserProvider,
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
            inner: SyntheticFontProvider::new().with_size(FONT, au(20)),
            rasterized: Mutex::default(),
        })
    }

    fn calls(&self) -> usize {
        self.rasterized.lock().unwrap().len()
    }
}

impl FontProvider for Counting {
    fn rasterize(&self, font: FontId, glyph: GlyphId) -> Result<GlyphBitmap, GraphicsError> {
        self.rasterized.lock().unwrap().push(glyph);
        self.inner.rasterize(font, glyph)
    }

    fn glyph_bounds(&self, font: FontId, glyph: GlyphId) -> Result<Option<Rect>, GraphicsError> {
        self.inner.glyph_bounds(font, glyph)
    }

    fn metrics(&self, font: FontId) -> Result<FaceMetrics, GraphicsError> {
        self.inner.metrics(font)
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        self.inner.glyph_for_char(font, character)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> Result<Au, GraphicsError> {
        self.inner.advance(font, glyph)
    }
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
    builder.draw_text(run, Color::BLACK, FONT).unwrap();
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
fn assert_bounds_match(fonts: &dyn FontProvider, glyph: GlyphId) {
    let bitmap = fonts.rasterize(FONT, glyph).unwrap();
    let expected = (!bitmap.is_empty()).then(|| {
        let width = Au::from_surface_length(bitmap.width()).unwrap();
        let height = Au::from_surface_length(bitmap.height()).unwrap();
        Rect::new(bitmap.bearing(), Size::new(width, height).unwrap())
    });

    assert_eq!(fonts.glyph_bounds(FONT, glyph), Ok(expected), "{glyph:?}");
}

#[test]
fn bounds_match_the_rasterized_bitmap() {
    for pixels in [1, 9, 16, 33] {
        let synthetic = SyntheticFontProvider::new().with_size(FONT, au(pixels));
        let outlines = TtfParserProvider::new()
            .with_face(FONT, support::face(&[1, 300, 599]), au(pixels))
            .unwrap();
        for index in 0..=4 {
            assert_bounds_match(&synthetic, GlyphId::new(index));
            assert_bounds_match(&outlines, GlyphId::new(index));
        }
    }
}

#[test]
fn bounds_of_an_unregistered_font_are_refused() {
    let unavailable = Err(GraphicsError::FontUnavailable { font: FONT });
    assert_eq!(
        TtfParserProvider::new().glyph_bounds(FONT, GLYPH),
        unavailable
    );
    assert_eq!(
        SyntheticFontProvider::new().glyph_bounds(FONT, GLYPH),
        unavailable
    );
}
