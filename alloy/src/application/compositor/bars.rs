//! The scrollbar strips beside the page (#468), rastered on surfaces of their
//! own and laid over the frame, so that they never touch the page's pixels.

use graphics::{
    AU_PER_PX, Au, DisplayListBuilder, GraphicsError, Rect, RenderBackend, Size, SurfaceSize,
};
use region::{ContentScroll, ScrollAxis};
use ui::{Scrollbars, paint_scrollbar_corner, paint_scrollbar_strip};

use super::frame::{Area, Layer};
use super::scene::BarStyle;
use crate::application::pipeline::raster_frame;

/// A layer of `full` size with `page` at its top left and the bars of `scroll`
/// beside it.
pub(super) fn framed(
    page: &Layer,
    full: SurfaceSize,
    scroll: ContentScroll,
    style: BarStyle,
    backend: &mut impl RenderBackend,
) -> Layer {
    let mut frame = Layer::blank(full);
    frame.paste(page, Area::whole(full));
    let Some(bars) = scrollbars(full, scroll, style) else {
        return frame;
    };
    for axis in [ScrollAxis::Vertical, ScrollAxis::Horizontal] {
        lay_over(&mut frame, bars.strip(axis), backend, |builder| {
            paint_scrollbar_strip(&bars, axis, style.highlight, builder)
        });
    }
    lay_over(&mut frame, bars.corner(), backend, |builder| {
        paint_scrollbar_corner(&style.theme, builder)
    });
    frame
}

/// The bars of a page area `full` pixels big.
fn scrollbars(full: SurfaceSize, scroll: ContentScroll, style: BarStyle) -> Option<Scrollbars> {
    let width = Au::from_surface_length(full.width())?;
    let height = Au::from_surface_length(full.height())?;
    let area = Size::new(width, height)?;
    Some(Scrollbars::new(area, scroll, style.theme))
}

fn lay_over<B: RenderBackend>(
    frame: &mut Layer,
    at: Option<Rect>,
    backend: &mut B,
    paint: impl FnOnce(&mut DisplayListBuilder) -> Result<(), GraphicsError>,
) {
    let Some(area) = at.and_then(area_of) else {
        return;
    };
    let mut builder = DisplayListBuilder::new();
    let drawn = paint(&mut builder)
        .and_then(|()| builder.build())
        .and_then(|list| raster_frame(backend, area.size(), &list));
    match drawn {
        Ok(framebuffer) => frame.paste(&Layer::from_framebuffer(&framebuffer), area),
        Err(error) => tracing::error!(%error, "a scrollbar could not be rastered"),
    }
}

fn area_of(rect: Rect) -> Option<Area> {
    let pixels = |length: Au| u32::try_from(length.raw() / AU_PER_PX).ok();
    Area::new(
        pixels(rect.min_x())?,
        pixels(rect.min_y())?,
        pixels(rect.size().width())?,
        pixels(rect.size().height())?,
    )
}
