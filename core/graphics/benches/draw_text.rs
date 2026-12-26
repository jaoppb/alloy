//! `DrawText` over a few thousand real glyphs (#235), and over pages shorter
//! and much longer than the window (#436).
//!
//! `cold` starts every iteration with a fresh provider (nothing rasterized
//! yet); `warm` reuses one that has already drawn the page once. The face is
//! `tests/data/fonts/DejaVuSans.ttf`, stored in Git LFS: without
//! `git lfs install` and `git lfs pull` the benchmark says so and measures nothing.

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
    Au, Color, DisplayList, DisplayListBuilder, FontId, FontProvider, FontSize, GlyphInstance,
    GlyphRun, Point, RenderBackend, SoftwareCpuBackend, SurfaceSize, TtfParserProvider,
};

const FONT: FontId = FontId::new(1);
const SIZE: FontSize = FontSize::new(Au::from_raw(16 * graphics::AU_PER_PX));
const SENTENCE: &str = "The quick brown fox jumps over the lazy dog; PACK MY BOX: 0123456789! ";
const LINES: i32 = 48;
const COLUMNS: usize = 80;
const WIDTH: u32 = 1024;
const HEIGHT: u32 = 960;
const WINDOW: (u32, u32) = (800, 600);
/// As many 19px lines as the window holds, and a hundred windows of them.
const WINDOW_LINES: i32 = 31;
const LONG_LINES: i32 = 3100;

/// The font's bytes, or `None` for a missing file or an unfetched LFS pointer.
fn font_bytes() -> Option<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fonts/DejaVuSans.ttf");
    let data = std::fs::read(path).ok()?;
    (!data.starts_with(b"version https://git-lfs")).then_some(data)
}

fn provider(data: &[u8]) -> Arc<TtfParserProvider> {
    Arc::new(
        TtfParserProvider::new()
            .with_face(FONT, data.to_vec())
            .expect("the committed font parses"),
    )
}

/// `lines` lines of `COLUMNS` glyphs each.
fn page(fonts: &TtfParserProvider, lines: i32) -> DisplayList {
    let mut characters = SENTENCE.chars().cycle();
    let mut builder = DisplayListBuilder::new();
    for line in 1..=lines {
        let baseline = Au::from_whole_px(line * 19).unwrap();
        let mut pen = Au::ZERO;
        let mut run = GlyphRun::new();
        for character in characters.by_ref().take(COLUMNS) {
            let glyph = fonts.glyph_for_char(FONT, character).unwrap();
            run.push(GlyphInstance::new(glyph, Point::new(pen, baseline)));
            pen = pen.saturating_add(fonts.advance(FONT, glyph, SIZE).unwrap());
        }
        builder.draw_text(run, Color::BLACK, FONT, SIZE).unwrap();
    }
    builder.build().unwrap()
}

fn draw(
    backend: &mut SoftwareCpuBackend<TtfParserProvider>,
    list: &DisplayList,
    surface: (u32, u32),
) {
    backend
        .begin_frame(SurfaceSize::new(surface.0, surface.1).unwrap())
        .unwrap();
    backend.submit(list).unwrap();
    backend.end_frame().unwrap();
}

fn bench_draw_text(c: &mut Criterion) {
    let Some(data) = font_bytes() else {
        eprintln!(
            "draw_text: SKIPPED, core/graphics/tests/data/fonts/DejaVuSans.ttf is missing \
             (a Git LFS pointer or no file). Run `git lfs install` once, then `git lfs pull`."
        );
        return;
    };
    let list = page(&provider(&data), LINES);
    let mut group = c.benchmark_group("draw_text_3840_glyphs");
    group.sample_size(10);

    group.bench_function("cold", |b| {
        b.iter_batched(
            || SoftwareCpuBackend::with_font_provider(provider(&data)),
            |mut backend| draw(&mut backend, &list, (WIDTH, HEIGHT)),
            BatchSize::PerIteration,
        );
    });

    let mut warm = SoftwareCpuBackend::with_font_provider(provider(&data));
    draw(&mut warm, &list, (WIDTH, HEIGHT));
    group.bench_function("warm", |b| {
        b.iter(|| draw(&mut warm, &list, (WIDTH, HEIGHT)));
    });
    group.finish();
}

/// An 800x600 window over a page that fits it and over one far taller (#436).
fn bench_window(c: &mut Criterion) {
    let Some(data) = font_bytes() else {
        return;
    };
    let mut group = c.benchmark_group("draw_text_800x600_window");
    group.sample_size(10);
    for (name, lines) in [("one_screen", WINDOW_LINES), ("long_page", LONG_LINES)] {
        let list = page(&provider(&data), lines);
        group.bench_function(format!("{name}/cold"), |b| {
            b.iter_batched(
                || SoftwareCpuBackend::with_font_provider(provider(&data)),
                |mut backend| draw(&mut backend, &list, WINDOW),
                BatchSize::PerIteration,
            );
        });
        let mut warm = SoftwareCpuBackend::with_font_provider(provider(&data));
        draw(&mut warm, &list, WINDOW);
        group.bench_function(format!("{name}/warm"), |b| {
            b.iter(|| draw(&mut warm, &list, WINDOW));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_draw_text, bench_window);
criterion_main!(benches);
