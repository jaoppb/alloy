//! Shift and fill (#371): a scroll moves the content layer's pixels and rasters
//! only the strips it exposes, from the retained `DisplayList`.

use browser::{PageLayout, ScrollOffset};
use graphics::{AU_PER_PX, Au, DisplayList, GraphicsError, RenderBackend, SurfaceSize};

use super::frame::{Area, Layer};
use crate::application::pipeline::raster_frame;

/// The last layout's drawing, and the offset the content layer shows it at.
pub(super) struct RetainedPage {
    pub(super) display_list: DisplayList,
    pub(super) page: PageLayout,
    pub(super) at: ScrollOffset,
    /// The size of the content layer, the viewport of this layout.
    pub(super) size: SurfaceSize,
}

impl RetainedPage {
    /// The layer showing the page at `to`, built from `layer`, which shows it at
    /// [`Self::at`]. A move of a whole viewport or more leaves nothing to keep.
    pub(super) fn shifted(
        &self,
        layer: &Layer,
        to: ScrollOffset,
        backend: &mut impl RenderBackend,
    ) -> Result<Layer, GraphicsError> {
        let size = self.size;
        let right = pixels_between(self.at.x(), to.x());
        let down = pixels_between(self.at.y(), to.y());
        if right.unsigned_abs() >= u64::from(size.width())
            || down.unsigned_abs() >= u64::from(size.height())
        {
            return self.drawn(to, Area::whole(size), backend);
        }
        let mut moved = layer.shifted(size, right, down);
        for strip in exposed_strips(size, right, down) {
            moved.paste(&self.drawn(to, strip, backend)?, strip);
        }
        Ok(moved)
    }

    /// `area` of the viewport when the page is scrolled to `at`, on its own
    /// surface.
    pub(super) fn drawn(
        &self,
        at: ScrollOffset,
        area: Area,
        backend: &mut impl RenderBackend,
    ) -> Result<Layer, GraphicsError> {
        let left = at.x().saturating_add(whole(area.x()));
        let top = at.y().saturating_add(whole(area.y()));
        let moved = self.display_list.translated(back(left), back(top));
        let framebuffer = raster_frame(backend, area.size(), &moved)?;
        Ok(Layer::from_framebuffer(&framebuffer))
    }
}

const fn back(distance: Au) -> Au {
    Au::ZERO.saturating_sub(distance)
}

fn whole(pixels: u32) -> Au {
    Au::from_surface_length(pixels).unwrap_or(Au::MAX_EXTENT)
}

/// The whole pixels from one snapped offset to another.
fn pixels_between(from: Au, to: Au) -> i64 {
    let distance = i64::from(to.raw()).saturating_sub(i64::from(from.raw()));
    distance.div_euclid(i64::from(AU_PER_PX))
}

/// The strips a move of `right` and `down` pixels uncovers, at most one per
/// axis. Both moves are shorter than the viewport.
fn exposed_strips(size: SurfaceSize, right: i64, down: i64) -> impl Iterator<Item = Area> {
    let columns =
        exposed(size.width(), right).and_then(|(x, width)| Area::new(x, 0, width, size.height()));
    let rows =
        exposed(size.height(), down).and_then(|(y, height)| Area::new(0, y, size.width(), height));
    [rows, columns].into_iter().flatten()
}

/// Where along an axis `length` long a move of `by` pixels uncovers, and how much.
fn exposed(length: u32, by: i64) -> Option<(u32, u32)> {
    let count = u32::try_from(by.unsigned_abs()).ok()?;
    let start = if by > 0 {
        length.checked_sub(count)?
    } else {
        0
    };
    (count > 0).then_some((start, count))
}
