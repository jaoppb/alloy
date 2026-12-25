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

fn pixel_count(width: u32, height: u32) -> usize {
    let width = usize::try_from(width).unwrap_or(usize::MAX);
    width.saturating_mul(usize::try_from(height).unwrap_or(usize::MAX))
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
    /// Stacks `chrome` over `content` into a frame of `viewport` size.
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
        viewport: SurfaceSize,
    ) -> Result<Self, AlloyError> {
        if chrome.width != viewport.width()
            || content.is_some_and(|layer| layer.width != viewport.width())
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
            pixels.extend_from_slice(&content.pixels);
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
