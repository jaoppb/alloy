//! The pixels of one layer, and the frame composed from the layers.

use graphics::Framebuffer;
use graphics::SurfaceSize as LayerSize;
use tracing::trace_span;
use window::{FrameView, Presenter, SurfaceSize};

use super::pixel::{BLANK, frame_pixels};
use crate::application::phase::PHASE;
use crate::error::AlloyError;

/// One cached layer in the presenter's pixel format.
///
/// Held between damages so a change to the *other* layer recomposes without
/// re-rasterizing this one (`ADR-0019` addendum, #108).
pub struct Layer {
    width: u32,
    pixels: Vec<u32>,
}

impl Layer {
    pub fn from_framebuffer(framebuffer: &Framebuffer) -> Self {
        Self {
            width: framebuffer.width(),
            pixels: frame_pixels(framebuffer),
        }
    }

    /// A layer of `size` with nothing drawn on it.
    pub fn blank(size: LayerSize) -> Self {
        Self {
            width: size.width(),
            pixels: vec![BLANK; pixel_count(size.width(), size.height())],
        }
    }

    /// What this layer shows once its view has moved `right` and `down`: the
    /// pixel at `(x, y)` is the one that was at `(x + right, y + down)`, and
    /// blank where there was none.
    pub fn shifted(&self, size: LayerSize, right: i64, down: i64) -> Self {
        let mut moved = Self::blank(size);
        let width = pixel_count(self.width, 1).max(1);
        let rows = moved.pixels.chunks_exact_mut(width);
        for (row, pixels) in rows.enumerate() {
            let from = offset_by(row, down);
            let old = from.and_then(|from| self.pixels.chunks_exact(width).nth(from));
            if let Some(old) = old {
                copy_shifted(pixels, old, right);
            }
        }
        moved
    }

    /// Writes `strip` over `area` of this layer.
    pub fn paste(&mut self, strip: &Self, area: Area) {
        let width = pixel_count(self.width, 1).max(1);
        let strip_width = pixel_count(strip.width, 1).max(1);
        let first_row = usize::try_from(area.y()).unwrap_or(usize::MAX);
        let first_column = usize::try_from(area.x()).unwrap_or(usize::MAX);
        let rows = self.pixels.chunks_exact_mut(width).skip(first_row);
        for (row, source) in rows.zip(strip.pixels.chunks_exact(strip_width)) {
            let into = row.iter_mut().skip(first_column);
            into.zip(source).for_each(|(pixel, drawn)| *pixel = *drawn);
        }
    }

    /// This layer cut or padded to `size`, for a layer kept across a viewport
    /// change.
    pub fn fitted(&self, size: LayerSize) -> Self {
        let mut fitted = Self::blank(size);
        let old_rows = self.pixels.chunks_exact(pixel_count(self.width, 1).max(1));
        let new_rows = fitted
            .pixels
            .chunks_exact_mut(pixel_count(size.width(), 1).max(1));
        new_rows.zip(old_rows).for_each(|(new_row, old_row)| {
            new_row
                .iter_mut()
                .zip(old_row)
                .for_each(|(pixel, kept)| *pixel = *kept);
        });
        fitted
    }
}

fn offset_by(position: usize, by: i64) -> Option<usize> {
    let position = i64::try_from(position).ok()?;
    usize::try_from(position.saturating_add(by)).ok()
}

fn copy_shifted(row: &mut [u32], old: &[u32], right: i64) {
    for (column, pixel) in row.iter_mut().enumerate() {
        let from = offset_by(column, right);
        if let Some(kept) = from.and_then(|from| old.get(from)) {
            *pixel = *kept;
        }
    }
}

fn pixel_count(width: u32, height: u32) -> usize {
    let width = usize::try_from(width).unwrap_or(usize::MAX);
    width.saturating_mul(usize::try_from(height).unwrap_or(usize::MAX))
}

/// A rectangle of a layer, in whole pixels, never empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    x: u32,
    y: u32,
    size: LayerSize,
}

impl Area {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Option<Self> {
        let size = LayerSize::new(width, height)?;
        Some(Self { x, y, size })
    }

    pub const fn whole(size: LayerSize) -> Self {
        Self { x: 0, y: 0, size }
    }

    pub const fn x(self) -> u32 {
        self.x
    }

    pub const fn y(self) -> u32 {
        self.y
    }

    pub const fn size(self) -> LayerSize {
        self.size
    }
}

/// What is shown beside the page: the scrollbar strips and the corner between
/// them (#468). Each is its own surface, joined to the page only in the frame.
#[derive(Default)]
pub struct Strips {
    pub(super) right: Option<Layer>,
    pub(super) bottom: Option<Layer>,
    pub(super) corner: Option<Layer>,
}

/// Appends the rows of `left`, each followed by the same row of `right`.
fn append_beside(pixels: &mut Vec<u32>, left: &Layer, right: Option<&Layer>) {
    let Some(right) = right else {
        pixels.extend_from_slice(&left.pixels);
        return;
    };
    let left_rows = left.pixels.chunks_exact(pixel_count(left.width, 1).max(1));
    let right_rows = right
        .pixels
        .chunks_exact(pixel_count(right.width, 1).max(1));
    for (row, beside) in left_rows.zip(right_rows) {
        pixels.extend_from_slice(row);
        pixels.extend_from_slice(beside);
    }
}

/// The pixels of the last frame the layers composed to, kept so a
/// `RedrawRequested` can re-blit them without re-rasterizing anything. This is
/// the "repaint is cheap, relayout is not" split the event loop rests on.
pub struct ComposedFrame {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

impl ComposedFrame {
    /// Stacks `chrome` over `content`, with its `strips` beside and below it,
    /// into a frame of `viewport` size.
    ///
    /// A viewport shorter than the chrome shows the top of the chrome and no
    /// content; `content` is `None` exactly when it has no rows (#118).
    ///
    /// # Errors
    ///
    /// [`AlloyError::InvalidDimensions`] if the layers do not stack to exactly
    /// `viewport.width() * viewport.height()` pixels.
    pub fn compose(
        chrome: &Layer,
        content: Option<&Layer>,
        strips: &Strips,
        viewport: SurfaceSize,
    ) -> Result<Self, AlloyError> {
        let beside = strips.right.as_ref().map_or(0, |strip| strip.width);
        if chrome.width != viewport.width()
            || content.is_some_and(|layer| layer.width.saturating_add(beside) != viewport.width())
        {
            return Err(AlloyError::InvalidDimensions);
        }
        let width_usize =
            usize::try_from(viewport.width()).map_err(|_| AlloyError::InvalidDimensions)?;
        let height_usize =
            usize::try_from(viewport.height()).map_err(|_| AlloyError::InvalidDimensions)?;
        let expected_len = width_usize.saturating_mul(height_usize);

        // A viewport shorter than the chrome shows only the chrome's top rows.
        let visible_chrome = chrome
            .pixels
            .get(..expected_len.min(chrome.pixels.len()))
            .ok_or(AlloyError::InvalidDimensions)?;
        let mut pixels = Vec::with_capacity(expected_len);
        pixels.extend_from_slice(visible_chrome);
        if let Some(content) = content {
            append_beside(&mut pixels, content, strips.right.as_ref());
        }
        if let Some(bottom) = strips.bottom.as_ref() {
            append_beside(&mut pixels, bottom, strips.corner.as_ref());
        }
        if pixels.len() != expected_len {
            return Err(AlloyError::InvalidDimensions);
        }

        Ok(Self {
            width: viewport.width(),
            height: viewport.height(),
            pixels,
        })
    }

    pub fn present<R: Presenter>(&self, presenter: &mut R) -> Result<(), AlloyError> {
        let view = FrameView::new(self.width, self.height, &self.pixels)
            .ok_or(AlloyError::InvalidDimensions)?;
        trace_span!(target: PHASE, "present").in_scope(|| presenter.present(view))?;
        Ok(())
    }
}
