//! `DrawText` over a few thousand real glyphs (#235).
//!
//! `cold` starts every iteration with a fresh provider (nothing rasterized
//! yet); `warm` reuses one that has already drawn the page once. The face is
//! `tests/data/fonts/DejaVuSans.ttf`, stored in Git LFS: without
//! `git lfs pull` the benchmark says so and measures nothing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::print_stderr,
    clippy::missing_docs_in_private_items
)]

use std::path::Path;
use std::sync::Arc;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use graphics::{
    Au, Color, DisplayList, DisplayListBuilder, FontId, FontProvider, GlyphInstance, GlyphRun,
    Point, RenderBackend, SoftwareCpuBackend, SurfaceSize, TtfParserProvider,
};

const FONT: FontId = FontId::new(1);
const SENTENCE: &str = "The quick brown fox jumps over the lazy dog; PACK MY BOX: 0123456789! ";
const LINES: i32 = 48;
const COLUMNS: usize = 80;
const WIDTH: u32 = 1024;
const HEIGHT: u32 = 960;

/// The font's bytes, or `None` for a missing file or an unfetched LFS pointer.
fn font_bytes() -> Option<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fonts/DejaVuSans.ttf");
    let data = std::fs::read(path).ok()?;
    (!data.starts_with(b"version https://git-lfs")).then_some(data)
}

fn provider(data: &[u8]) -> Arc<TtfParserProvider> {
    let size = Au::from_whole_px(16).unwrap();
    Arc::new(
        TtfParserProvider::new()
            .with_face(FONT, data.to_vec(), size)
            .expect("the committed font parses"),
    )
}

/// `LINES` lines of `COLUMNS` glyphs each.
fn page(fonts: &TtfParserProvider) -> DisplayList {
    let mut characters = SENTENCE.chars().cycle();
    let mut builder = DisplayListBuilder::new();
    for line in 1..=LINES {
        let baseline = Au::from_whole_px(line * 19).unwrap();
        let mut pen = Au::ZERO;
        let mut run = GlyphRun::new();
        for character in characters.by_ref().take(COLUMNS) {
            let glyph = fonts.glyph_for_char(FONT, character).unwrap();
            run.push(GlyphInstance::new(glyph, Point::new(pen, baseline)));
            pen = pen.saturating_add(fonts.advance(FONT, glyph).unwrap());
        }
        builder.draw_text(run, Color::BLACK, FONT).unwrap();
    }
    builder.build().unwrap()
}

fn draw(backend: &mut SoftwareCpuBackend<TtfParserProvider>, list: &DisplayList) {
    backend
        .begin_frame(SurfaceSize::new(WIDTH, HEIGHT).unwrap())
        .unwrap();
    backend.submit(list).unwrap();
    backend.end_frame().unwrap();
}

fn bench_draw_text(c: &mut Criterion) {
    let Some(data) = font_bytes() else {
        eprintln!(
            "draw_text: SKIPPED, core/graphics/tests/data/fonts/DejaVuSans.ttf is missing \
             (a Git LFS pointer or no file). Run `git lfs pull` and try again."
        );
        return;
    };
    let list = page(&provider(&data));
    let mut group = c.benchmark_group("draw_text_3840_glyphs");
    group.sample_size(10);

    group.bench_function("cold", |b| {
        b.iter_batched(
            || SoftwareCpuBackend::with_font_provider(provider(&data)),
            |mut backend| draw(&mut backend, &list),
            BatchSize::PerIteration,
        );
    });

    let mut warm = SoftwareCpuBackend::with_font_provider(provider(&data));
    draw(&mut warm, &list);
    group.bench_function("warm", |b| b.iter(|| draw(&mut warm, &list)));
    group.finish();
}

criterion_group!(benches, bench_draw_text);
criterion_main!(benches);
