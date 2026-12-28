//! Scrolling through the pump and the compositor (#371): the pixels the
//! presenter receives, what gets rastered, and where clicks land.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use browser::{FetchPayload, FetchResult, image_id_of};
use graphics::{
    Au, BackendTier, Color, DisplayList, Framebuffer, GraphicsError, ImageProvider, RenderBackend,
    SurfaceSize,
};
use window::{
    HeadlessWindowSystem, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers, PhysicalPosition,
    PointerButton, RecordingPresenter, ScrollDelta, ScrollMovement, WindowEvent, WindowSystem as _,
};

use super::test_support::{
    FakeWeb, SoftwareBackend, TestApp, app_over, app_with_backends, deliver, load, pump,
};
use crate::application::compositor::Damage;
use crate::composition::initial_window_attributes;

const PAGE: &str = "http://example.com/page";

/// A page larger than the window both ways, with text, borders and an image
/// scaled from its natural size.
const TALL: &str = concat!(
    "<html><body style='margin:0;width:1500px'>",
    "<p style='border:3px solid red'>The quick brown fox jumps over the lazy dog</p>",
    "<img src=x.png width=37 height=53>",
    "<div style='height:300px;border:7px dashed blue;margin-left:600px'>inside</div>",
    "<a href='other' style='display:block;width:200px;height:60px;background:#0a0'>link</a>",
    "<div style='height:900px;background:#ddd;width:700px'>more words here</div>",
    "<h2 id=s>section</h2>",
    "<div style='height:900px'></div>",
    "</body></html>"
);

fn window_size() -> window::SurfaceSize {
    initial_window_attributes().unwrap().initial_size()
}

fn headless() -> (HeadlessWindowSystem, RecordingPresenter) {
    let mut system = HeadlessWindowSystem::new();
    system
        .create_window(&initial_window_attributes().unwrap())
        .unwrap();
    (system, RecordingPresenter::new())
}

fn frame(presenter: &RecordingPresenter) -> Vec<u32> {
    presenter.last_frame().unwrap().pixels().to_vec()
}

fn pixel() -> Framebuffer {
    let size = SurfaceSize::new(5, 7).unwrap();
    Framebuffer::filled(size, Color::rgb(200, 100, 0)).unwrap()
}

/// Loads `markup` at [`PAGE`] with its image decoded, and presents it.
fn shown<B: RenderBackend>(
    app: &mut TestApp<B>,
    system: &mut HeadlessWindowSystem,
    presenter: &mut RecordingPresenter,
    markup: &str,
) {
    load(app, markup, PAGE);
    let tree = app.browsing.document().unwrap().tree();
    let snapshot = css::snapshot(tree, tree.document());
    let image = snapshot
        .nodes_in_document_order()
        .find(|&id| snapshot.node(id).and_then(css::NodeRef::tag_str) == Some("img"));
    if let Some(image) = image {
        let navigation = app.browsing.current_navigation();
        let payload = FetchPayload::Image(image_id_of(image), Ok(pixel().into()));
        deliver(app, FetchResult::new(navigation, payload));
        while let Some(result) = app.next_ready_fetch() {
            app.complete_fetch(result);
        }
    }
    app.render(presenter);
    system.request_redraw();
}

fn wheel(system: &mut HeadlessWindowSystem, x: f64, y: f64) {
    system.schedule(WindowEvent::Scroll {
        delta: ScrollDelta::Pixels(ScrollMovement::new(x, y).unwrap()),
        modifiers: Modifiers::NONE,
    });
}

fn press(system: &mut HeadlessWindowSystem, logical: LogicalKey) {
    system.schedule(WindowEvent::Key(KeyEvent::new(
        logical,
        KeyCode::UNIDENTIFIED,
        KeyState::Pressed,
    )));
}

/// The frame a redraw of the whole page gives at the current offset.
fn redrawn<B: RenderBackend>(app: &mut TestApp<B>, presenter: &mut RecordingPresenter) -> Vec<u32> {
    app.damage.record(Damage::Content);
    app.render(presenter);
    frame(presenter)
}

#[test]
fn a_shifted_layer_is_byte_identical_to_a_full_redraw_at_that_offset() {
    let (mut system, mut presenter) = headless();
    let mut app = app_over(FakeWeb::new(), window_size());
    shown(&mut app, &mut system, &mut presenter, TALL);
    let steps = [
        (0.0, 1.0),
        (0.0, 40.0),
        (33.0, 0.0),
        (17.0, 91.0),
        (-9.0, -53.0),
        (250.0, 13.0),
        (0.0, 5000.0),
        (-5000.0, -7.0),
        (0.0, -333.0),
        (0.4, 0.4),
        (0.4, 0.4),
    ];

    for (x, y) in steps {
        wheel(&mut system, x, y);
        pump(&mut system, &mut presenter, &mut app);
        let shifted = frame(&presenter);

        assert!(
            shifted.eq(&redrawn(&mut app, &mut presenter)),
            "after a step of ({x}, {y}) to {:?}",
            app.browsing.scroll_offset()
        );
    }
}

#[test]
fn scrolling_moves_the_content_rows_without_a_relayout_and_presents_once() {
    let (mut system, mut presenter) = headless();
    let mut app = app_over(FakeWeb::new(), window_size());
    shown(&mut app, &mut system, &mut presenter, TALL);
    pump(&mut system, &mut presenter, &mut app);
    let relayouts = app.stats().relayouts();
    let before = frame(&presenter);
    let presents = presenter.present_count();
    let chrome_pixels = {
        let width = usize::try_from(window_size().width()).unwrap();
        let rows = window_size()
            .height()
            .saturating_sub(app.ui_tree.content_size().unwrap().unwrap().height());
        width.saturating_mul(usize::try_from(rows).unwrap())
    };

    wheel(&mut system, 0.0, 30.0);
    wheel(&mut system, 0.0, 30.0);
    press(&mut system, LogicalKey::ArrowDown);
    pump(&mut system, &mut presenter, &mut app);

    let after = frame(&presenter);
    assert_eq!(
        Some(app.browsing.scroll_offset().y()),
        Au::from_whole_px(100)
    );
    assert_eq!(app.stats().relayouts(), relayouts);
    assert_eq!(presenter.present_count(), presents.saturating_add(1));
    assert_eq!(before[..chrome_pixels], after[..chrome_pixels]);
    assert_ne!(before[chrome_pixels..], after[chrome_pixels..]);
}

/// Records each surface it is asked for, and refuses those `refuses` says.
struct Surfaces {
    inner: SoftwareBackend,
    begun: Arc<Mutex<Vec<(u32, u32)>>>,
    refused_below: Arc<AtomicU32>,
}

impl RenderBackend for Surfaces {
    fn tier(&self) -> BackendTier {
        self.inner.tier()
    }

    fn begin_frame(&mut self, surface: SurfaceSize) -> Result<(), GraphicsError> {
        if surface.height() < self.refused_below.load(Ordering::Relaxed) {
            return Err(GraphicsError::SurfaceLost);
        }
        self.begun
            .lock()
            .unwrap()
            .push((surface.width(), surface.height()));
        self.inner.begin_frame(surface)
    }

    fn submit(&mut self, display_list: &DisplayList) -> Result<(), GraphicsError> {
        self.inner.submit(display_list)
    }

    fn end_frame(&mut self) -> Result<(), GraphicsError> {
        self.inner.end_frame()
    }

    fn read_back(&self) -> Result<Framebuffer, GraphicsError> {
        self.inner.read_back()
    }

    fn bind_images(&mut self, images: Arc<dyn ImageProvider>) {
        self.inner.bind_images(images);
    }
}

struct Watched {
    system: HeadlessWindowSystem,
    presenter: RecordingPresenter,
    app: TestApp<Surfaces>,
    begun: Arc<Mutex<Vec<(u32, u32)>>>,
    refused_below: Arc<AtomicU32>,
}

impl Watched {
    fn new() -> Self {
        let begun = Arc::new(Mutex::new(Vec::new()));
        let refused_below = Arc::new(AtomicU32::new(0));
        // The chrome's backend, built first, also rasters the scrollbars: only
        // the page's is watched.
        let mut watch = Some((Arc::default(), Arc::default()));
        let app = app_with_backends(FakeWeb::new(), window_size(), |inner| {
            let (begun, refused_below) = watch
                .take()
                .unwrap_or_else(|| (Arc::clone(&begun), Arc::clone(&refused_below)));
            Surfaces {
                inner,
                begun,
                refused_below,
            }
        });
        let (system, presenter) = headless();
        let mut watched = Self {
            system,
            presenter,
            app,
            begun,
            refused_below,
        };
        shown(
            &mut watched.app,
            &mut watched.system,
            &mut watched.presenter,
            TALL,
        );
        watched.begun.lock().unwrap().clear();
        watched
    }

    fn scroll(&mut self, y: f64) {
        wheel(&mut self.system, 0.0, y);
        crate::application::event_loop::pump_once(
            &mut self.system,
            &mut self.presenter,
            &mut self.app,
        )
        .unwrap();
    }

    /// The page's viewport: what the two scrollbar strips leave.
    fn page_size(&self) -> (u32, u32) {
        let area = self.app.ui_tree.content_size().unwrap().unwrap();
        let strip = 15;
        (
            area.width().saturating_sub(strip),
            area.height().saturating_sub(strip),
        )
    }

    fn content_rows(&self) -> u32 {
        self.page_size().1
    }
}

#[test]
fn a_small_step_rasters_only_a_strip() {
    let mut watched = Watched::new();

    watched.scroll(40.0);

    assert_eq!(
        *watched.begun.lock().unwrap(),
        [(watched.page_size().0, 40)]
    );
}

#[test]
fn a_strip_that_fails_redraws_the_whole_layer() {
    let mut watched = Watched::new();
    watched
        .refused_below
        .store(watched.content_rows(), Ordering::Relaxed);

    watched.scroll(40.0);

    let rows = watched.content_rows();
    assert_eq!(
        *watched.begun.lock().unwrap(),
        [(watched.page_size().0, rows)]
    );
    let shifted = frame(&watched.presenter);
    watched.refused_below.store(0, Ordering::Relaxed);
    assert!(shifted.eq(&redrawn(&mut watched.app, &mut watched.presenter)));
}

#[test]
fn a_scroll_that_cannot_be_drawn_keeps_the_pixels_and_the_offset_on_screen() {
    let mut watched = Watched::new();
    let before = frame(&watched.presenter);
    watched.refused_below.store(u32::MAX, Ordering::Relaxed);

    watched.scroll(40.0);

    assert!(frame(&watched.presenter).eq(&before));
    assert_eq!(watched.app.browsing.scroll_offset().y().raw(), 0);
}

fn click_at(system: &mut HeadlessWindowSystem, x: f64, y: f64) {
    system.schedule(WindowEvent::PointerMoved {
        position: PhysicalPosition::new(x, y),
    });
    system.schedule(WindowEvent::PointerButton {
        button: PointerButton::Left,
        state: window::ButtonState::Pressed,
        modifiers: window::Modifiers::NONE,
    });
}

/// The window row of the link's middle, unscrolled.
fn link_row(app: &TestApp) -> f64 {
    let link = app.browsing.content_regions().next().unwrap();
    let chrome = window_size()
        .height()
        .saturating_sub(app.ui_tree.content_size().unwrap().unwrap().height());
    f64::from(link.bounds().min_y().to_px().get()) + f64::from(chrome) + 10.0
}

fn scrolled_to_the_link(scroll_in_the_click_batch: bool) -> usize {
    let (mut system, mut presenter) = headless();
    let target = network::Url::parse("http://example.com/other").unwrap();
    let mut app = app_over(
        FakeWeb::new().with_page(target, "<p>other</p>"),
        window_size(),
    );
    shown(&mut app, &mut system, &mut presenter, TALL);
    let row = link_row(&app) - 200.0;
    let navigations = app.stats().navigations();

    wheel(&mut system, 0.0, 200.0);
    if !scroll_in_the_click_batch {
        pump(&mut system, &mut presenter, &mut app);
    }
    click_at(&mut system, 20.0, row);
    pump(&mut system, &mut presenter, &mut app);
    pump(&mut system, &mut presenter, &mut app);
    app.stats().navigations().saturating_sub(navigations)
}

#[test]
fn a_link_clicked_after_scrolling_is_the_one_under_the_pointer() {
    assert_eq!(scrolled_to_the_link(false), 1);
}

#[test]
fn a_click_in_the_same_batch_as_a_scroll_hits_what_was_on_screen() {
    assert_eq!(scrolled_to_the_link(true), 0, "the link was 200px lower");
}

/// Where `#s` sits, as the offset it asks for.
fn section_offset(app: &TestApp) -> f32 {
    app.browsing.scroll_offset().y().to_px().get()
}

#[test]
fn a_section_address_lands_on_its_target_also_after_a_late_image() {
    let (mut system, mut presenter) = headless();
    let mut app = app_over(FakeWeb::new(), window_size());
    let markup = "<body style='margin:0'><img src=x.png><h2 id=s>s</h2>\
                  <div style='height:2000px'></div></body>";
    let address = format!("{PAGE}#s");
    load(&mut app, markup, &address);
    app.render(&mut presenter);
    let before = section_offset(&app);

    let tree = app.browsing.document().unwrap().tree();
    let snapshot = css::snapshot(tree, tree.document());
    let image = snapshot
        .nodes_in_document_order()
        .find(|&id| snapshot.node(id).and_then(css::NodeRef::tag_str) == Some("img"))
        .unwrap();
    let navigation = app.browsing.current_navigation();
    let tall = Framebuffer::filled(SurfaceSize::new(5, 300).unwrap(), Color::BLACK).unwrap();
    let payload = FetchPayload::Image(image_id_of(image), Ok(tall.into()));
    deliver(&app, FetchResult::new(navigation, payload));
    pump(&mut system, &mut presenter, &mut app);

    assert!(
        section_offset(&app) > before + 200.0,
        "{before} then {}",
        section_offset(&app)
    );
}

#[test]
fn a_section_link_and_a_full_address_to_it_scroll_without_a_fetch() {
    let (mut system, mut presenter) = headless();
    let mut app = app_over(FakeWeb::new(), window_size());
    shown(&mut app, &mut system, &mut presenter, TALL);
    let navigations = app.stats().navigations();

    app.navigate(network::Url::parse(&format!("{PAGE}#s")).unwrap());
    pump(&mut system, &mut presenter, &mut app);

    assert!(section_offset(&app) > 0.0);
    assert_eq!(app.stats().navigations(), navigations);
    assert_eq!(app.ui.omnibox().text(), format!("{PAGE}#s"));
}

#[test]
fn a_viewport_that_hides_its_overflow_ignores_the_wheel() {
    let (mut system, mut presenter) = headless();
    let mut app = app_over(FakeWeb::new(), window_size());
    let markup = "<body style='overflow:hidden'><div style='height:2000px'></div></body>";
    shown(&mut app, &mut system, &mut presenter, markup);

    wheel(&mut system, 0.0, 100.0);
    pump(&mut system, &mut presenter, &mut app);

    assert_eq!(app.browsing.scroll_offset().y().raw(), 0);
}

#[test]
fn hidden_overflow_of_a_box_does_not_lengthen_the_page() {
    let (mut system, mut presenter) = headless();
    let mut app = app_over(FakeWeb::new(), window_size());
    let markup = "<body style='margin:0'><div style='height:100px;overflow:hidden'>\
                  <div style='height:2000px'></div></div></body>";
    shown(&mut app, &mut system, &mut presenter, markup);

    wheel(&mut system, 0.0, 100.0);
    pump(&mut system, &mut presenter, &mut app);

    assert_eq!(app.browsing.scroll_offset().y().raw(), 0);
}
