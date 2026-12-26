//! Every render or present failure the session survives is logged (#236).
//!
//! Its own test binary with a single test: the subscriber is the process-wide one, and a scoped
//! one would race other tests' callsites.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use alloy::application::paint::DEFAULT_FONT;
use alloy::infrastructure::{SleepPause, ThreadFetchExecutor};
use alloy::{BrowserApp, BrowserServices, Compositor, DEFAULT_FONT_SIZE};
use graphics::{
    BackendTier, DisplayList, Framebuffer, GraphicsError, ImageProvider, RenderBackend,
    SurfaceSize as LayerSize, SyntheticFontProvider,
};
use network::{AllowAllPolicy, MockTransport, Url};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};
use ui::Keymap;
use window::{
    FrameView, HeadlessWindowSystem, Presenter, SurfaceSize, WindowAttributes, WindowError,
    WindowSystem as _, WindowTitle,
};

#[derive(Clone, Default)]
struct Errors(Arc<Mutex<Vec<String>>>);

impl Errors {
    fn contains(&self, message: &str) -> bool {
        self.0.lock().unwrap().iter().any(|seen| seen == message)
    }
}

impl<S: Subscriber> Layer<S> for Errors {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            event.record(&mut Message(self));
        }
    }
}

struct Message<'a>(&'a Errors);

impl Visit for Message<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn core::fmt::Debug) {
        if field.name() == "message" {
            self.0.0.lock().unwrap().push(format!("{value:?}"));
        }
    }
}

/// A backend whose surface is always lost.
struct LostSurface;

impl RenderBackend for LostSurface {
    fn tier(&self) -> BackendTier {
        BackendTier::Software
    }

    fn bind_images(&mut self, _images: Arc<dyn ImageProvider>) {}

    fn begin_frame(&mut self, _size: LayerSize) -> Result<(), GraphicsError> {
        Err(GraphicsError::SurfaceLost)
    }

    fn submit(&mut self, _list: &DisplayList) -> Result<(), GraphicsError> {
        Err(GraphicsError::SurfaceLost)
    }

    fn end_frame(&mut self) -> Result<(), GraphicsError> {
        Err(GraphicsError::SurfaceLost)
    }

    fn read_back(&self) -> Result<Framebuffer, GraphicsError> {
        Err(GraphicsError::SurfaceLost)
    }
}

struct RefusingPresenter;

impl Presenter for RefusingPresenter {
    fn present(&mut self, _frame: FrameView<'_>) -> Result<(), WindowError> {
        Err(WindowError::creation_failed("the surface is gone"))
    }
}

#[test]
fn every_survived_failure_is_logged() {
    let errors = Errors::default();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(errors.clone()))
        .unwrap();
    let fonts = Arc::new(SyntheticFontProvider::new().with_size(DEFAULT_FONT, DEFAULT_FONT_SIZE));
    // The mock answers nothing: the error page is still a document to lay out.
    let (executor, inbox) =
        ThreadFetchExecutor::connected(MockTransport::new(), AllowAllPolicy::new());
    let services = BrowserServices::new(fonts, executor, inbox, SleepPause);
    let size = SurfaceSize::new(320, 240).unwrap();
    let mut system = HeadlessWindowSystem::new();
    system
        .create_window(&WindowAttributes::new(WindowTitle::from("alloy"), size))
        .unwrap();
    let compositor = Compositor::new(LostSurface, LostSurface);
    let mut app = BrowserApp::new(
        size,
        services,
        compositor,
        Keymap::for_host(platform::HostOs::Other),
    );

    let mut cycles = 0;
    app.run_until(
        &Url::parse("http://example.com/").unwrap(),
        &mut system,
        &mut RefusingPresenter,
        |_| {
            cycles += 1;
            errors.contains("the page could not be rastered") || cycles > 2_000
        },
    )
    .unwrap();

    for message in [
        "the chrome could not be rastered",
        "the page could not be rastered",
        "the error card could not be rastered",
        "the frame could not be presented",
    ] {
        assert!(errors.contains(message), "not logged: {message}");
    }
}
