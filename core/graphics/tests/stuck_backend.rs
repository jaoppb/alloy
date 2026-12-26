//! The conformance suite refuses a backend that one failed `submit` leaves
//! stuck (#236).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use graphics::{
    BackendTier, DisplayList, FrameOperation, FrameState, Framebuffer, GraphicsError,
    ImageProvider, RenderBackend, SoftwareCpuBackend, SurfaceSize, SyntheticFontProvider,
};

/// The software backend, except that a frame whose submit failed can no longer
/// be ended.
struct StuckBackend {
    inner: SoftwareCpuBackend<SyntheticFontProvider>,
    stuck: bool,
}

impl RenderBackend for StuckBackend {
    fn tier(&self) -> BackendTier {
        self.inner.tier()
    }

    fn bind_images(&mut self, images: Arc<dyn ImageProvider>) {
        self.inner.bind_images(images);
    }

    fn begin_frame(&mut self, size: SurfaceSize) -> Result<(), GraphicsError> {
        self.inner.begin_frame(size)
    }

    fn submit(&mut self, list: &DisplayList) -> Result<(), GraphicsError> {
        let submitted = self.inner.submit(list);
        self.stuck |= matches!(submitted, Err(GraphicsError::ImageUnavailable { .. }));
        submitted
    }

    fn end_frame(&mut self) -> Result<(), GraphicsError> {
        if self.stuck {
            return Err(GraphicsError::FrameOutOfOrder {
                attempted: FrameOperation::EndFrame,
                state: FrameState::Recording,
            });
        }
        self.inner.end_frame()
    }

    fn read_back(&self) -> Result<Framebuffer, GraphicsError> {
        self.inner.read_back()
    }
}

#[test]
#[should_panic(expected = "end_frame after a failed submit must be valid")]
fn a_backend_stuck_by_a_failed_submit_fails_the_suite() {
    graphics::conformance::run_backend_suite(&mut StuckBackend {
        inner: SoftwareCpuBackend::new(),
        stuck: false,
    });
}

/// The software backend, except that ending a frame whose submit failed reports
/// an error of its own and leaves the frame recording.
struct NeverRecoversBackend {
    inner: SoftwareCpuBackend<SyntheticFontProvider>,
    failed: bool,
}

impl RenderBackend for NeverRecoversBackend {
    fn tier(&self) -> BackendTier {
        self.inner.tier()
    }

    fn bind_images(&mut self, images: Arc<dyn ImageProvider>) {
        self.inner.bind_images(images);
    }

    fn begin_frame(&mut self, size: SurfaceSize) -> Result<(), GraphicsError> {
        self.inner.begin_frame(size)
    }

    fn submit(&mut self, list: &DisplayList) -> Result<(), GraphicsError> {
        let submitted = self.inner.submit(list);
        self.failed |= matches!(submitted, Err(GraphicsError::ImageUnavailable { .. }));
        submitted
    }

    fn end_frame(&mut self) -> Result<(), GraphicsError> {
        if self.failed {
            return Err(GraphicsError::SurfaceLost);
        }
        self.inner.end_frame()
    }

    fn read_back(&self) -> Result<Framebuffer, GraphicsError> {
        self.inner.read_back()
    }
}

#[test]
#[should_panic(expected = "after a failed submit: begin_frame must succeed")]
fn a_backend_that_cannot_begin_again_after_a_failed_submit_fails_the_suite() {
    graphics::conformance::run_backend_suite(&mut NeverRecoversBackend {
        inner: SoftwareCpuBackend::new(),
        failed: false,
    });
}
