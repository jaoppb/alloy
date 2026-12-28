//! Every phase of a pump cycle reports a `tracing` span under `alloy::phase` (ADR-0014, #391).
//!
//! Its own test binary with a single test: the subscriber is the process-wide one, and a scoped
//! one would race other tests' callsites.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use alloy::infrastructure::{SessionClock, SleepPause, ThreadFetchExecutor};
use alloy::{BrowserApp, BrowserServices, software_compositor};
use graphics::SyntheticFontProvider;
use network::{AllowAllPolicy, MockTransport, Url};
use tracing::span::Attributes;
use tracing::{Id, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};
use ui::Keymap;
use window::{
    HeadlessWindowSystem, RecordingPresenter, SurfaceSize, WindowAttributes, WindowSystem as _,
    WindowTitle,
};

#[derive(Clone, Default)]
struct PhaseNames(Arc<Mutex<BTreeSet<&'static str>>>);

impl<S: Subscriber> Layer<S> for PhaseNames {
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: Context<'_, S>) {
        if attributes.metadata().target() == "alloy::phase" {
            self.0.lock().unwrap().insert(attributes.metadata().name());
        }
    }
}

#[test]
fn a_loaded_page_reports_a_span_for_every_phase() {
    let phases = PhaseNames::default();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(phases.clone()))
        .unwrap();
    let fonts = Arc::new(SyntheticFontProvider::new());
    let compositor = software_compositor(&fonts);
    // The mock answers nothing: the error page is still a document to lay out and paint.
    let (executor, inbox) =
        ThreadFetchExecutor::connected(MockTransport::new(), AllowAllPolicy::new());
    let services = BrowserServices::new(
        fonts,
        executor,
        inbox,
        SleepPause,
        Box::new(SessionClock::default()),
    );
    let size = SurfaceSize::new(320, 240).unwrap();
    let mut system = HeadlessWindowSystem::new();
    system
        .create_window(&WindowAttributes::new(WindowTitle::from("alloy"), size))
        .unwrap();
    let mut app = BrowserApp::new(
        size,
        services,
        compositor,
        Keymap::for_host(platform::HostOs::Other),
    );

    app.run_until_first_frame(
        &Url::parse("http://example.com/").unwrap(),
        &mut system,
        &mut RecordingPresenter::new(),
    )
    .unwrap();

    let seen: Vec<_> = phases.0.lock().unwrap().iter().copied().collect();
    assert_eq!(
        seen,
        [
            "cascade",
            "chrome",
            "compose",
            "convert",
            "fetch",
            "input",
            "layout",
            "paint",
            "present",
            "pump",
            "raster",
            "relayout",
            "scrollbars",
        ]
    );
}
