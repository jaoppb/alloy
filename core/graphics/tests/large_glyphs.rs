//! A letter too large to fill whole is filled only where it is seen, with the
//! pixels the whole fill has (#57). The face is built in memory, see `support`.

#![cfg(feature = "software-backend")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use graphics::{
    Au, Color, DisplayList, DisplayListBuilder, FaceMetrics, FontId, FontProvider, FontRequest,
    FontSize, Framebuffer, GlyphBitmap, GlyphId, GlyphInstance, GlyphRun, GraphicsError, Point,
    PxRect, Rect, RenderBackend, Size, SoftwareCpuBackend, SurfaceSize, TtfParserProvider,
};

const FONT: FontId = FontId::new(1);
const GLYPH: GlyphId = GlyphId::new(1);
const SURFACE: u32 = 320;

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

const fn size(pixels: i32) -> FontSize {
    FontSize::new(au(pixels))
}

fn outlines() -> TtfParserProvider {
    TtfParserProvider::new()
        .with_face(FONT, support::face(&[900]))
        .unwrap()
}

/// Counts the whole fills, and answers `rasterize_within` with the outlines or,
/// standing for the reference, by cutting the whole mask out of them.
struct Counting {
    outlines: TtfParserProvider,
    whole: AtomicU32,
    fill_whole: bool,
}

impl Counting {
    fn new(fill_whole: bool) -> Arc<Self> {
        Arc::new(Self {
            outlines: outlines(),
            whole: AtomicU32::new(0),
            fill_whole,
        })
    }
}

impl FontProvider for Counting {
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError> {
        self.outlines.face(request)
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        self.outlines.face_for_char(request, character)
    }

    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        self.whole.fetch_add(1, Ordering::Relaxed);
        self.outlines.rasterize(font, glyph, size)
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        if self.fill_whole {
            return self.outlines.rasterize(font, glyph, size);
        }
        self.outlines.rasterize_within(font, glyph, size, area)
    }

    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        self.outlines.glyph_bounds(font, glyph, size)
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        self.outlines.metrics(font, size)
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        self.outlines.glyph_for_char(font, character)
    }

    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        self.outlines.advance(font, glyph, size)
    }
}

/// One glyph at `pen`, cut by `clip`.
fn list(pixels: i32, pen: Point, clip: Option<PxRect>) -> DisplayList {
    let mut builder = DisplayListBuilder::new();
    if let Some(region) = clip {
        builder.push_clip(region).unwrap();
    }
    let run = GlyphRun::from_glyphs([GlyphInstance::new(GLYPH, pen)]);
    builder
        .draw_text(run, Color::BLACK, FONT, size(pixels))
        .unwrap();
    if clip.is_some() {
        builder.pop_clip().unwrap();
    }
    builder.build().unwrap()
}

fn draw(fonts: &Arc<Counting>, list: &DisplayList) -> Framebuffer {
    let mut backend = SoftwareCpuBackend::with_font_provider(Arc::clone(fonts));
    backend
        .begin_frame(SurfaceSize::new(SURFACE, SURFACE).unwrap())
        .unwrap();
    backend.submit(list).unwrap();
    backend.end_frame().unwrap();
    backend.read_back().unwrap()
}

#[test]
fn drawing_by_parts_gives_the_pixels_of_drawing_whole() {
    let clips = [
        None,
        Some(PxRect::from_px(40.5, 33.25, 101.0, 57.75)),
        // A strip, as a scroll rasters it.
        Some(PxRect::from_px(0.0, 300.0, 320.0, 7.0)),
    ];
    let pens = [
        Point::new(au(3), au(200)),
        Point::new(Au::from_raw(-12_345), Au::from_raw(23_456)),
    ];
    for pixels in [200, 257, 300, 1000] {
        for clip in clips {
            for pen in pens {
                let list = list(pixels, pen, clip);

                let parts = draw(&Counting::new(false), &list);
                let whole = draw(&Counting::new(true), &list);

                assert_eq!(
                    parts.as_rgba8(),
                    whole.as_rgba8(),
                    "{pixels}px at {pen} under {}",
                    clip.is_some()
                );
            }
        }
    }
}

#[test]
fn a_part_holds_the_coverage_of_the_whole_mask_at_the_same_place() {
    let fonts = outlines();
    let size = size(400);
    let whole = fonts.rasterize(FONT, GLYPH, size).unwrap();
    let area = Rect::new(
        Point::new(au(30), au(-200)),
        Size::new(au(50), au(40)).unwrap(),
    );

    let part = fonts.rasterize_within(FONT, GLYPH, size, area).unwrap();

    let shift = |part: Au, whole: Au| u32::try_from((part.raw() - whole.raw()) / 64).unwrap();
    let left = shift(part.bearing().horizontal(), whole.bearing().horizontal());
    let top = shift(part.bearing().vertical(), whole.bearing().vertical());
    assert!(part.width() < whole.width() && part.height() < whole.height());
    for row in 0..part.height() {
        for column in 0..part.width() {
            assert_eq!(
                part.coverage_at(column, row),
                whole.coverage_at(column + left, row + top)
            );
        }
    }
}

#[test]
fn a_glyph_of_the_largest_size_is_never_filled_whole() {
    let fonts = Counting::new(false);
    let list = list(100_000, Point::new(Au::ZERO, au(4000)), None);

    let frame = draw(&fonts, &list);

    assert_eq!(fonts.whole.load(Ordering::Relaxed), 0);
    assert!(frame.as_rgba8().iter().any(|&byte| byte != u8::MAX));
}
