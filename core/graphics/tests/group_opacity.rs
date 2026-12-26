//! An opacity scope composites as one group (CSS Color 4 §3.3, #55).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use graphics::{
    Au, Color, DisplayList, DisplayListBuilder, FontId, FontProvider, FontSize, Framebuffer,
    GlyphInstance, GlyphRun, LayerBudget, Point, PxRect, RenderBackend, SoftwareCpuBackend,
    SurfaceSize, SyntheticFontProvider,
};

const GREEN: Color = Color::rgb(0, 255, 0);

fn render_within(budget: LayerBudget, list: &DisplayList) -> Framebuffer {
    let mut backend = SoftwareCpuBackend::new().with_layer_budget(budget);
    backend
        .begin_frame(SurfaceSize::new(4, 1).unwrap())
        .unwrap();
    backend.submit(list).unwrap();
    backend.end_frame().unwrap();
    backend.read_back().unwrap()
}

fn render(list: &DisplayList) -> Framebuffer {
    render_within(LayerBudget::default(), list)
}

fn fill(builder: &mut DisplayListBuilder, left: f32, width: f32, color: Color) {
    builder
        .draw_rect(PxRect::from_px(left, 0.0, width, 1.0), color)
        .unwrap();
}

/// Black over the left half of a green box, at `opacity`.
fn overlapping_group(opacity: f32) -> DisplayList {
    let mut builder = DisplayListBuilder::new();
    builder.push_opacity(opacity).unwrap();
    fill(&mut builder, 0.0, 4.0, GREEN);
    fill(&mut builder, 0.0, 2.0, Color::BLACK);
    builder.pop_opacity().unwrap();
    builder.build().unwrap()
}

#[test]
fn overlapping_draws_do_not_show_through_each_other() {
    let frame = render(&overlapping_group(0.2));

    assert_eq!(frame.pixel(0, 0), Some(Color::rgb(204, 204, 204)));
    assert_eq!(frame.pixel(3, 0), Some(Color::rgb(204, 255, 204)));
}

#[test]
fn a_group_past_the_budget_fades_each_draw() {
    let frame = render_within(LayerBudget::from_bytes(0), &overlapping_group(0.2));

    assert_eq!(frame.pixel(0, 0), Some(Color::rgb(163, 204, 163)));
}

#[test]
fn a_budget_holds_only_the_outer_of_two_nested_groups() {
    let mut builder = DisplayListBuilder::new();
    builder.push_opacity(0.5).unwrap();
    fill(&mut builder, 0.0, 4.0, Color::WHITE);
    builder.push_opacity(0.2).unwrap();
    fill(&mut builder, 0.0, 4.0, GREEN);
    fill(&mut builder, 0.0, 2.0, Color::BLACK);
    builder.pop_opacity().unwrap();
    builder.pop_opacity().unwrap();
    let list = builder.build().unwrap();

    // Four pixels of four bytes: one group's backdrop and no more.
    let bounded = render_within(LayerBudget::from_bytes(16), &list);
    let unbounded = render(&list);

    assert_ne!(bounded.pixel(0, 0), unbounded.pixel(0, 0));
    assert_eq!(bounded.pixel(3, 0), unbounded.pixel(3, 0));
}

#[test]
fn a_group_nested_in_a_group_composites_twice() {
    let mut builder = DisplayListBuilder::new();
    builder.push_opacity(0.5).unwrap();
    builder.push_opacity(0.5).unwrap();
    fill(&mut builder, 0.0, 4.0, GREEN);
    fill(&mut builder, 0.0, 2.0, Color::BLACK);
    builder.pop_opacity().unwrap();
    builder.pop_opacity().unwrap();

    let frame = render(&builder.build().unwrap());

    assert_eq!(frame.pixel(0, 0), Some(Color::rgb(191, 191, 191)));
    assert_eq!(frame.pixel(3, 0), Some(Color::rgb(191, 255, 191)));
}

#[test]
fn a_group_is_cut_by_its_clip_and_leaves_the_rest_untouched() {
    let mut builder = DisplayListBuilder::new();
    builder
        .push_clip(PxRect::from_px(0.0, 0.0, 2.0, 1.0))
        .unwrap();
    builder.push_opacity(0.2).unwrap();
    fill(&mut builder, 0.0, 4.0, GREEN);
    fill(&mut builder, 0.0, 4.0, Color::BLACK);
    builder.pop_opacity().unwrap();
    builder.pop_clip().unwrap();

    let frame = render(&builder.build().unwrap());

    assert_eq!(frame.pixel(1, 0), Some(Color::rgb(204, 204, 204)));
    assert_eq!(frame.pixel(2, 0), Some(Color::WHITE));
}

#[test]
fn a_transparent_group_paints_nothing() {
    let frame = render(&overlapping_group(0.0));

    assert_eq!(frame.pixel(0, 0), Some(Color::WHITE));
}

#[test]
fn thousands_of_nested_groups_stay_within_the_budget() {
    let mut builder = DisplayListBuilder::new();
    for _ in 0..5_000 {
        builder.push_opacity(0.9).unwrap();
        fill(&mut builder, 0.0, 4.0, Color::BLACK);
    }
    for _ in 0..5_000 {
        builder.pop_opacity().unwrap();
    }

    let frame = render_within(LayerBudget::from_bytes(64), &builder.build().unwrap());

    // Four layers fit; every other group fades its draw, and the pile is black
    // apart from the little white the four let through.
    let darkness = frame.pixel(0, 0).unwrap();
    assert_ne!(darkness, Color::BLACK, "no layer was opened");
}

#[test]
fn a_closed_group_gives_its_bytes_back_to_the_budget() {
    let mut builder = DisplayListBuilder::new();
    for _ in 0..2 {
        builder.push_opacity(0.2).unwrap();
        fill(&mut builder, 0.0, 4.0, GREEN);
        fill(&mut builder, 0.0, 2.0, Color::BLACK);
        builder.pop_opacity().unwrap();
    }
    let list = builder.build().unwrap();

    // One group's backdrop at a time.
    assert_eq!(
        render_within(LayerBudget::from_bytes(16), &list),
        render(&list)
    );
}

#[test]
fn text_stops_at_the_clip_edge() {
    let mut builder = DisplayListBuilder::new();
    builder
        .push_clip(PxRect::from_px(0.0, 0.0, 40.0, 5.0))
        .unwrap();
    let mut glyphs = GlyphRun::new();
    let fonts = Arc::new(SyntheticFontProvider::new());
    let glyph = fonts.glyph_for_char(FontId::new(1), 'M').unwrap();
    let pen = Point::new(Au::ZERO, Au::from_whole_px(10).unwrap());
    glyphs.push(GlyphInstance::new(glyph, pen));
    builder
        .draw_text(
            glyphs,
            Color::BLACK,
            FontId::new(1),
            FontSize::new(Au::from_raw(16 * graphics::AU_PER_PX)),
        )
        .unwrap();
    builder.pop_clip().unwrap();

    let mut backend = SoftwareCpuBackend::with_font_provider(fonts);
    backend
        .begin_frame(SurfaceSize::new(40, 20).unwrap())
        .unwrap();
    backend.submit(&builder.build().unwrap()).unwrap();
    backend.end_frame().unwrap();
    let frame = backend.read_back().unwrap();

    let painted = |row| (0..40).any(|column| frame.pixel(column, row) != Some(Color::WHITE));
    assert!(painted(4), "the glyph reaches the last row inside the clip");
    assert!((5..20).all(|row| !painted(row)));
}
