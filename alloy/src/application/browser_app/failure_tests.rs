//! A frame that fails to raster or present never ends the session (#236).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use browser::{FetchPayload, FetchResult, LoadedDocument, error_page};
use graphics::{
    BackendTier, DisplayList, Framebuffer, GraphicsError, ImageProvider, RenderBackend,
    SurfaceSize as LayerSize,
};
use ui::OmniboxTheme;
use window::{
    FrameView, HeadlessWindowSystem, Presenter, RecordingPresenter, SurfaceSize, WindowError,
    WindowEvent, WindowSystem as _,
};

use super::test_support::{FakeWeb, SoftwareBackend, TestApp, app_with_backends, deliver, load};
use crate::application::compositor::Damage;
use crate::application::event_loop::pump_once;
use crate::application::pipeline::raster_frame;
use crate::composition::initial_window_attributes;

const PAGE: &str =
    r#"<html><body style="background-color: #123456"><a href="/next">next</a></body></html>"#;
const URL: &str = "http://example.com/";

/// How many submits are still to fail.
#[derive(Clone, Default)]
struct Failures(Arc<AtomicUsize>);

impl Failures {
    fn next(&self, count: usize) {
        self.0.store(count, Ordering::SeqCst);
    }

    fn take_one(&self) -> bool {
        self.0
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok()
    }
}

/// The software backend, losing its surface on the submits `failures` names.
/// Like any failed submit it leaves the frame recording.
struct FailingBackend {
    inner: SoftwareBackend,
    failures: Failures,
    end_failures: Failures,
}

impl RenderBackend for FailingBackend {
    fn tier(&self) -> BackendTier {
        self.inner.tier()
    }

    fn bind_images(&mut self, images: Arc<dyn ImageProvider>) {
        self.inner.bind_images(images);
    }

    fn begin_frame(&mut self, size: LayerSize) -> Result<(), GraphicsError> {
        self.inner.begin_frame(size)
    }

    fn submit(&mut self, list: &DisplayList) -> Result<(), GraphicsError> {
        if self.failures.take_one() {
            return Err(GraphicsError::SurfaceLost);
        }
        self.inner.submit(list)
    }

    fn end_frame(&mut self) -> Result<(), GraphicsError> {
        let ended = self.inner.end_frame();
        if self.end_failures.take_one() {
            return Err(GraphicsError::ReadbackFailed { tier: self.tier() });
        }
        ended
    }

    fn read_back(&self) -> Result<Framebuffer, GraphicsError> {
        self.inner.read_back()
    }
}

/// A recording presenter that refuses the next `refusals` frames.
#[derive(Default)]
struct FailingPresenter {
    inner: RecordingPresenter,
    refusals: usize,
    attempts: usize,
}

impl Presenter for FailingPresenter {
    fn present(&mut self, frame: FrameView<'_>) -> Result<(), WindowError> {
        self.attempts = self.attempts.saturating_add(1);
        if let Some(left) = self.refusals.checked_sub(1) {
            self.refusals = left;
            return Err(WindowError::creation_failed("the surface is gone"));
        }
        self.inner.present(frame)
    }
}

struct Session {
    system: HeadlessWindowSystem,
    presenter: FailingPresenter,
    app: TestApp<FailingBackend>,
    chrome: Failures,
    content: Failures,
}

impl Session {
    /// A window with `PAGE` loaded and nothing pumped yet.
    fn new() -> Self {
        let attributes = initial_window_attributes().unwrap();
        let mut system = HeadlessWindowSystem::new();
        system.create_window(&attributes).unwrap();
        let (chrome, content) = (Failures::default(), Failures::default());
        let mut failures = [chrome.clone(), content.clone()].into_iter();
        let mut app = app_with_backends(FakeWeb::new(), attributes.initial_size(), |inner| {
            FailingBackend {
                inner,
                failures: failures.next().unwrap(),
                end_failures: Failures::default(),
            }
        });
        load(&mut app, PAGE, URL);
        Self {
            system,
            presenter: FailingPresenter::default(),
            app,
            chrome,
            content,
        }
    }

    fn pump(&mut self) {
        pump_once(&mut self.system, &mut self.presenter, &mut self.app).unwrap();
    }

    /// Pumps until the redraws a pump asks for have been served.
    fn settle(&mut self) {
        for _ in 0..8 {
            self.pump();
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        let size = SurfaceSize::new(width, height).unwrap();
        self.system.schedule(WindowEvent::Resized(size));
        self.pump();
    }

    /// The chrome rows and the content rows of the frame on screen.
    fn screen(&self) -> (Vec<u32>, Vec<u32>) {
        let frame = self
            .presenter
            .inner
            .last_frame()
            .expect("a frame on screen");
        let width = usize::try_from(frame.width()).unwrap();
        let rows = usize::try_from(
            OmniboxTheme::DEFAULT.chrome_height().to_au().raw() / graphics::AU_PER_PX,
        )
        .unwrap();
        let (chrome, content) = frame.pixels().split_at(rows.saturating_mul(width));
        (chrome.to_vec(), content.to_vec())
    }
}

/// The content rows a navigation to the error page saying `message` shows.
fn card_pixels(message: &str) -> Vec<u32> {
    let mut session = Session::new();
    let loaded = LoadedDocument::new(
        error_page(message).unwrap(),
        network::Url::parse(URL).unwrap(),
    );
    let result = FetchResult::new(
        session.app.browsing.current_navigation(),
        FetchPayload::Document(Ok(loaded)),
    );
    deliver(&session.app, result);
    session.pump();
    session.screen().1
}

fn healthy_screen() -> (Vec<u32>, Vec<u32>) {
    let mut session = Session::new();
    session.pump();
    session.screen()
}

#[test]
fn a_page_that_fails_to_raster_shows_the_error_card_under_the_chrome() {
    let mut session = Session::new();
    session.content.next(1);

    session.pump();

    let (chrome, content) = session.screen();
    assert_eq!(chrome, healthy_screen().0);
    assert_eq!(
        content,
        card_pixels(&GraphicsError::SurfaceLost.to_string())
    );
    assert_eq!(session.app.stats().relayouts(), 0);
    assert_eq!(session.app.browsing.content_regions().count(), 0);
    let base = session.app.browsing.document().unwrap().base_url().unwrap();
    assert_eq!(base.to_string(), URL);
}

#[test]
fn the_error_card_takes_over_from_a_shown_page_with_no_links() {
    let mut session = Session::new();
    session.pump();
    assert!(session.app.browsing.content_regions().next().is_some());

    session.content.next(1);
    session.resize(640, 480);

    assert_eq!(session.app.browsing.content_regions().count(), 0);
}

#[test]
fn the_real_page_is_tried_again_only_when_new_damage_arrives() {
    let mut session = Session::new();
    session.content.next(1);
    session.settle();
    let presents = session.presenter.attempts;

    session.settle();
    assert_eq!(session.presenter.attempts, presents);
    assert_eq!(session.app.stats().relayouts(), 0);

    session.resize(640, 480);
    assert_eq!(session.app.stats().relayouts(), 1);
    assert!(session.app.browsing.content_regions().next().is_some());
}

#[test]
fn a_card_that_fails_too_leaves_the_content_blank_under_the_chrome() {
    let mut session = Session::new();
    session.content.next(2);

    session.pump();

    let (chrome, content) = session.screen();
    assert_eq!(chrome, healthy_screen().0);
    assert!(content.iter().all(|&pixel| pixel == 0xFFFF_FFFF));
}

#[test]
fn chrome_that_never_rastered_is_blank_over_the_page() {
    let mut session = Session::new();
    session.chrome.next(1);

    session.pump();

    let (chrome, content) = session.screen();
    assert!(chrome.iter().all(|&pixel| pixel == 0xFFFF_FFFF));
    assert_eq!(content, healthy_screen().1);
    assert_eq!(session.app.stats().relayouts(), 1);
}

#[test]
fn chrome_that_fails_to_raster_again_keeps_the_last_strip_at_the_new_width() {
    let mut session = Session::new();
    session.pump();
    let (before, _) = session.screen();

    session.chrome.next(1);
    session.resize(640, 480);

    let (after, _) = session.screen();
    let kept: Vec<u32> = before
        .chunks(before.len() / (after.len() / 640))
        .flat_map(|row| row[..640].to_vec())
        .collect();
    assert_eq!(after, kept);
}

#[test]
fn a_failed_chrome_is_drawn_again_by_any_later_damage_but_not_by_a_redraw() {
    let mut session = Session::new();
    session.chrome.next(1);
    session.settle();

    session.system.schedule(WindowEvent::RedrawRequested);
    session.settle();
    assert!(session.screen().0.iter().all(|&pixel| pixel == 0xFFFF_FFFF));

    session.app.damage.record(Damage::Content);
    session.pump();
    assert_eq!(session.screen(), healthy_screen());

    // Recovered: content damage leaves the strip alone again.
    session.chrome.next(1);
    session.app.damage.record(Damage::Content);
    session.pump();
    assert!(session.chrome.take_one(), "the chrome was rastered again");
}

#[test]
fn a_kept_strip_is_padded_blank_when_the_window_widens() {
    let mut session = Session::new();
    session.pump();
    let (before, _) = session.screen();
    let width =
        usize::try_from(initial_window_attributes().unwrap().initial_size().width()).unwrap();

    session.chrome.next(1);
    session.resize(1024, 600);

    let (after, _) = session.screen();
    for (kept, row) in before.chunks(width).zip(after.chunks(1024)) {
        assert_eq!(&row[..width], kept);
        assert!(row[width..].iter().all(|&pixel| pixel == 0xFFFF_FFFF));
    }
}

#[test]
fn links_take_effect_only_once_their_page_is_on_screen() {
    let mut session = Session::new();
    session.pump();
    session.presenter.refusals = usize::MAX;
    load(
        &mut session.app,
        r#"<html><body><a href="/a">a</a> <a href="/b">b</a></body></html>"#,
        "http://example.com/second",
    );
    session.settle();
    assert_eq!(session.app.browsing.content_regions().count(), 0);

    session.presenter.refusals = 0;
    session.system.schedule(WindowEvent::RedrawRequested);
    session.pump();

    // Two links, each a region for its box and one for its text.
    assert_eq!(session.app.browsing.content_regions().count(), 4);
}

#[test]
fn a_page_never_shown_is_not_counted_once_the_card_replaces_it() {
    let mut session = Session::new();
    session.presenter.refusals = usize::MAX;
    session.settle();

    session.presenter.refusals = 0;
    session.content.next(1);
    session.resize(640, 480);

    assert_eq!(session.app.stats().relayouts(), 0);
    assert_eq!(session.app.browsing.content_regions().count(), 0);
}

#[test]
fn the_submit_error_outlives_one_from_ending_the_frame() {
    let failures = Failures::default();
    failures.next(1);
    let end_failures = Failures::default();
    end_failures.next(1);
    let mut backend = FailingBackend {
        inner: SoftwareBackend::new(),
        failures,
        end_failures,
    };

    let outcome = raster_frame(
        &mut backend,
        LayerSize::new(2, 2).unwrap(),
        &DisplayList::empty(),
    );

    assert_eq!(outcome.unwrap_err(), GraphicsError::SurfaceLost);
}

#[test]
fn a_refused_present_is_retried_and_the_page_counts_once_it_shows() {
    let mut session = Session::new();
    session.presenter.refusals = 1;

    session.pump();
    assert_eq!(session.app.stats().relayouts(), 0);
    session.settle();

    assert_eq!(session.screen(), healthy_screen());
    assert_eq!(session.app.stats().relayouts(), 1);
}

#[test]
fn a_presenter_that_keeps_refusing_is_retried_three_times_and_then_left() {
    let mut session = Session::new();
    session.presenter.refusals = usize::MAX;

    session.settle();
    assert_eq!(session.presenter.attempts, 4);

    session.resize(640, 480);
    session.settle();
    assert_eq!(session.presenter.attempts, 5);
}

#[test]
fn a_successful_present_restores_the_three_retries() {
    let mut session = Session::new();
    session.presenter.refusals = usize::MAX;
    session.settle();
    session.presenter.refusals = 0;
    session.resize(640, 480);
    session.settle();
    let attempts = session.presenter.attempts;

    session.presenter.refusals = usize::MAX;
    session.resize(800, 600);
    session.settle();

    assert_eq!(session.presenter.attempts, attempts + 4);
}
