//! The scrollbar strips beside the page (#468), rastered on surfaces of their
//! own and joined to the page in the frame, so that they never touch its
//! pixels.

use graphics::{
    AU_PER_PX, Au, DisplayListBuilder, GraphicsError, Rect, RenderBackend, Size, SurfaceSize,
};
use region::{ContentScroll, ScrollAxis};
use ui::{Scrollbars, paint_scrollbar_corner, paint_scrollbar_strip};

use super::frame::{Layer, Strips};
use super::scene::BarStyle;
use crate::application::pipeline::raster_frame;

/// The strips of `scroll` for a page area `full` pixels big. One that cannot be
/// rastered is left blank.
pub(super) fn strips(
    full: SurfaceSize,
    scroll: ContentScroll,
    style: BarStyle,
    backend: &mut impl RenderBackend,
) -> Strips {
    let Some(bars) = scrollbars(full, scroll, style) else {
        return Strips::default();
    };
    let mut strip = |axis| {
        rastered(bars.strip(axis), backend, |builder| {
            paint_scrollbar_strip(&bars, axis, style.highlight, builder)
        })
    };
    let right = strip(ScrollAxis::Vertical);
    let bottom = strip(ScrollAxis::Horizontal);
    let corner = rastered(bars.corner(), backend, |builder| {
        paint_scrollbar_corner(&style.theme, builder)
    });
    Strips {
        right,
        bottom,
        corner,
    }
}

/// The bars of a page area `full` pixels big.
fn scrollbars(full: SurfaceSize, scroll: ContentScroll, style: BarStyle) -> Option<Scrollbars> {
    let width = Au::from_surface_length(full.width())?;
    let height = Au::from_surface_length(full.height())?;
    let area = Size::new(width, height)?;
    Some(Scrollbars::new(area, scroll, style.theme))
}

fn rastered<B: RenderBackend>(
    at: Option<Rect>,
    backend: &mut B,
    paint: impl FnOnce(&mut DisplayListBuilder) -> Result<(), GraphicsError>,
) -> Option<Layer> {
    let size = at.and_then(|rect| size_of(rect.size()))?;
    let mut builder = DisplayListBuilder::new();
    let drawn = paint(&mut builder)
        .and_then(|()| builder.build())
        .and_then(|list| raster_frame(backend, size, &list));
    Some(match drawn {
        Ok(framebuffer) => Layer::from_framebuffer(&framebuffer),
        Err(error) => {
            tracing::error!(%error, "a scrollbar could not be rastered");
            Layer::blank(size)
        }
    })
}

fn size_of(size: Size) -> Option<SurfaceSize> {
    let pixels = |length: Au| u32::try_from(length.raw() / AU_PER_PX).ok();
    SurfaceSize::new(pixels(size.width())?, pixels(size.height())?)
}
