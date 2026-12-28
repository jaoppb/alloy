//! End-to-end integration tests for user navigation and link interactions.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_raw_string_hashes
)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use alloy::application::FetchExecutor;
use alloy::infrastructure::{PngImageDecoder, SessionClock, SleepPause, ThreadFetchExecutor};
use alloy::{BrowserApp, BrowserServices, Compositor, software_compositor};
use browser::{FetchRequest, NavigationId};
use graphics::{SoftwareCpuBackend, SyntheticFontProvider};
use network::{
    AllowAllPolicy, HeaderMap, HeaderName, HeaderValue, HttpResponse, MockTransport, StatusCode,
    Url,
};
use ui::{Keymap, OmniboxTheme};
use window::{
    CursorIcon, FunctionKey, HeadlessWindowSystem, KeyCode, KeyEvent, KeyState, LogicalKey,
    PhysicalPosition, PointerButton, PumpStatus, RecordingPresenter, WindowAttributes, WindowError,
    WindowEvent, WindowId, WindowSystem, WindowTitle,
};

/// The deterministic synthetic font keeps these tests independent of the
/// host's installed fonts.
fn services(
    transport: MockTransport,
) -> BrowserServices<
    SyntheticFontProvider,
    ThreadFetchExecutor<MockTransport, AllowAllPolicy, PngImageDecoder>,
    SleepPause,
> {
    let (fetch_executor, fetch_inbox) =
        ThreadFetchExecutor::connected(transport, AllowAllPolicy::new());
    BrowserServices::new(
        font_provider(),
        fetch_executor,
        fetch_inbox,
        SleepPause,
        Box::new(SessionClock::default()),
    )
}

fn font_provider() -> Arc<SyntheticFontProvider> {
    Arc::new(SyntheticFontProvider::new())
}

fn compositor() -> Compositor<SoftwareCpuBackend<SyntheticFontProvider>> {
    software_compositor(&font_provider())
}

/// 20 px into the page, which starts below the default theme's chrome bar —
/// inside the `display: block` link both click tests put at the top.
fn link_position() -> PhysicalPosition {
    let chrome_height = f64::from(OmniboxTheme::DEFAULT.chrome_height().to_px().get());
    PhysicalPosition::new(20.0, chrome_height + 20.0)
}

fn text_response(body: &str) -> HttpResponse {
    let mut headers = HeaderMap::new();
    headers.set(
        HeaderName::content_type(),
        HeaderValue::from_text("text/html").expect("valid header value"),
    );
    HttpResponse::new(StatusCode::OK, headers, network::Body::from_text(body))
}

/// A [`WindowSystem`] decorator that injects one simulated mouse click on the
/// first pump after `page_ready` is set.
///
/// The page's navigation is fetched on a background thread, so a click on a
/// fixed pump number can land before the page is laid out: it then hits no
/// link target, is never repeated, and the loop waits forever for a
/// navigation that cannot happen (it hung a Windows CI job for 30 minutes).
/// Gating the click on the loop's own stats removes that race.
struct ClickWhenReadyWindowSystem {
    inner: HeadlessWindowSystem,
    click_position: Option<PhysicalPosition>,
    page_ready: Rc<Cell<bool>>,
}

impl ClickWhenReadyWindowSystem {
    fn new(click_position: PhysicalPosition, page_ready: Rc<Cell<bool>>) -> Self {
        Self {
            inner: HeadlessWindowSystem::new(),
            click_position: Some(click_position),
            page_ready,
        }
    }
}

impl WindowSystem for ClickWhenReadyWindowSystem {
    fn create_window(&mut self, attrs: &WindowAttributes) -> Result<WindowId, WindowError> {
        self.inner.create_window(attrs)
    }

    fn pump_events(
        &mut self,
        sink: &mut dyn FnMut(WindowEvent),
    ) -> Result<PumpStatus, WindowError> {
        if self.page_ready.get()
            && let Some(position) = self.click_position.take()
        {
            sink(WindowEvent::PointerMoved { position });
            sink(WindowEvent::PointerButton {
                button: PointerButton::Left,
                state: window::ButtonState::Pressed,
                modifiers: window::Modifiers::NONE,
            });
        }
        self.inner.pump_events(sink)
    }

    fn request_redraw(&mut self) {
        self.inner.request_redraw();
    }

    fn set_title(&mut self, title: WindowTitle) {
        self.inner.set_title(title);
    }

    fn set_cursor(&mut self, icon: CursorIcon) {
        self.inner.set_cursor(icon);
    }
}

/// Presses F5 once, on the first pump after `page_ready` is set.
struct ReloadWhenReadyWindowSystem {
    inner: HeadlessWindowSystem,
    pressed: bool,
    page_ready: Rc<Cell<bool>>,
}

impl WindowSystem for ReloadWhenReadyWindowSystem {
    fn create_window(&mut self, attrs: &WindowAttributes) -> Result<WindowId, WindowError> {
        self.inner.create_window(attrs)
    }

    fn pump_events(
        &mut self,
        sink: &mut dyn FnMut(WindowEvent),
    ) -> Result<PumpStatus, WindowError> {
        if self.page_ready.get() && !self.pressed {
            self.pressed = true;
            let f5 = FunctionKey::new(5).expect("F5 exists");
            sink(WindowEvent::Key(KeyEvent::new(
                LogicalKey::Function(f5),
                KeyCode::F5,
                KeyState::Pressed,
            )));
        }
        self.inner.pump_events(sink)
    }

    fn request_redraw(&mut self) {
        self.inner.request_redraw();
    }

    fn set_title(&mut self, title: WindowTitle) {
        self.inner.set_title(title);
    }

    fn set_cursor(&mut self, icon: CursorIcon) {
        self.inner.set_cursor(icon);
    }
}

/// Issue #373: reload asks the transport for the same page a second time.
#[test]
fn reload_fetches_the_page_a_second_time() {
    let url = Url::parse("http://example.com/page.html").unwrap();
    let requested = Arc::new(Mutex::new(Vec::new()));
    let transport = MockTransport::new()
        .with_response(url.clone(), text_response("<!DOCTYPE html><p>page</p>"));
    let (inner, fetch_inbox) = ThreadFetchExecutor::connected(transport, AllowAllPolicy::new());
    let executor = RecordingExecutor {
        inner,
        requested: Arc::clone(&requested),
    };
    let services = BrowserServices::new(
        font_provider(),
        executor,
        fetch_inbox,
        SleepPause,
        Box::new(SessionClock::default()),
    );
    let page_ready = Rc::new(Cell::new(false));
    let mut system = ReloadWhenReadyWindowSystem {
        inner: HeadlessWindowSystem::new(),
        pressed: false,
        page_ready: Rc::clone(&page_ready),
    };
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    let attributes = WindowAttributes::new(WindowTitle::from("test"), size);
    system.create_window(&attributes).unwrap();

    let mut cycles = 0_usize;
    BrowserApp::new(
        size,
        services,
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(&url, &mut system, &mut presenter, |stats| {
        cycles += 1;
        page_ready.set(first_page_laid_out(stats));
        stats.navigations() >= 2 || cycles >= MAX_LOOP_CYCLES
    })
    .expect("browser loop runs");

    assert_eq!(
        *requested.lock().unwrap(),
        [url.to_string(), url.to_string()]
    );
}

/// How many loop cycles a test may run before it gives up. At the loop's
/// 4 ms idle poll this is several seconds — far beyond a healthy run — so a
/// regression fails its assertion instead of hanging CI.
const MAX_LOOP_CYCLES: usize = 2_500;

/// Whether the first document has been applied and laid out, so its link
/// targets exist and a click can hit one.
const fn first_page_laid_out(stats: &alloy::LoopStats) -> bool {
    stats.navigations() >= 1 && stats.relayouts() >= 1
}

#[test]
fn clicking_a_link_navigates_to_destination_page() {
    let page_a = r##"
        <!DOCTYPE html>
        <html>
        <body>
            <a href="page-b.html" style="display: block; width: 100px; height: 50px;">Link to B</a>
        </body>
        </html>
    "##;
    let page_b = r##"
        <!DOCTYPE html>
        <html>
        <body>
            <h1>Page B Loaded Successfully</h1>
        </body>
        </html>
    "##;

    let url_a = Url::parse("http://example.com/page-a.html").unwrap();
    let url_b = Url::parse("http://example.com/page-b.html").unwrap();

    let transport = MockTransport::new()
        .with_response(url_a.clone(), text_response(page_a))
        .with_response(url_b, text_response(page_b));
    let page_ready = Rc::new(Cell::new(false));
    let mut system = ClickWhenReadyWindowSystem::new(link_position(), Rc::clone(&page_ready));
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    let attributes = WindowAttributes::new(WindowTitle::from("test"), size);
    system.create_window(&attributes).unwrap();

    let mut cycles = 0_usize;
    let stats = BrowserApp::new(
        size,
        services(transport),
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(&url_a, &mut system, &mut presenter, |stats| {
        cycles += 1;
        page_ready.set(first_page_laid_out(stats));
        stats.navigations() >= 2 || cycles >= MAX_LOOP_CYCLES
    })
    .expect("browser loop runs and navigates");

    assert_eq!(
        stats.navigations(),
        2,
        "must have completed 2 navigations (initial load + clicked link)"
    );
}

#[test]
fn clicking_an_anchor_fragment_does_not_trigger_network_navigation() {
    let page_with_anchor = r##"
        <!DOCTYPE html>
        <html>
        <body>
            <a href="#section" style="display: block; width: 100px; height: 50px;">Jump to Section</a>
        </body>
        </html>
    "##;

    let start_url = Url::parse("http://example.com/index.html").unwrap();

    let transport =
        MockTransport::new().with_response(start_url.clone(), text_response(page_with_anchor));
    let page_ready = Rc::new(Cell::new(false));
    let mut system = ClickWhenReadyWindowSystem::new(link_position(), Rc::clone(&page_ready));
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    let attributes = WindowAttributes::new(WindowTitle::from("test"), size);
    system.create_window(&attributes).unwrap();

    // Run until the click has been delivered and a few more cycles have had
    // the chance to start (wrongly) a network navigation.
    let mut cycles = 0_usize;
    let mut cycles_since_ready = 0_usize;
    let stats = BrowserApp::new(
        size,
        services(transport),
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(&start_url, &mut system, &mut presenter, |stats| {
        cycles += 1;
        page_ready.set(first_page_laid_out(stats));
        if page_ready.get() {
            cycles_since_ready += 1;
        }
        cycles_since_ready >= 15 || cycles >= MAX_LOOP_CYCLES
    })
    .expect("browser loop runs");

    assert_eq!(
        stats.navigations(),
        1,
        "in-page anchor must not trigger additional network navigation"
    );
}

/// A [`FetchExecutor`] that records every URL the browser asks for.
struct RecordingExecutor {
    inner: ThreadFetchExecutor<MockTransport, AllowAllPolicy, PngImageDecoder>,
    requested: Arc<Mutex<Vec<String>>>,
}

impl FetchExecutor for RecordingExecutor {
    fn execute(&self, request: FetchRequest, navigation: NavigationId) {
        self.requested
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.url().to_string());
        self.inner.execute(request, navigation);
    }

    fn discard_superseded(&self, current: NavigationId) {
        self.inner.discard_superseded(current);
    }
}

/// Issue #472: an unquoted address keeps its slashes into the requests the browser makes.
#[test]
fn unquoted_addresses_request_the_full_urls() {
    let page = "<!DOCTYPE html><html><head><link rel=stylesheet href=css/site.css></head><body>\
        <a href=/docs/page-b.html style='display: block; width: 100px; height: 50px;'>B</a>\
        <img src=img/a.png></body></html>";
    let start_url = Url::parse("http://example.com/dir/index.html").unwrap();
    let requested = Arc::new(Mutex::new(Vec::new()));
    let transport = MockTransport::new().with_response(start_url.clone(), text_response(page));
    let (inner, fetch_inbox) = ThreadFetchExecutor::connected(transport, AllowAllPolicy::new());
    let executor = RecordingExecutor {
        inner,
        requested: Arc::clone(&requested),
    };
    let services = BrowserServices::new(
        font_provider(),
        executor,
        fetch_inbox,
        SleepPause,
        Box::new(SessionClock::default()),
    );
    let page_ready = Rc::new(Cell::new(false));
    let mut system = ClickWhenReadyWindowSystem::new(link_position(), Rc::clone(&page_ready));
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    let attributes = WindowAttributes::new(WindowTitle::from("test"), size);
    system.create_window(&attributes).unwrap();

    let mut cycles = 0_usize;
    BrowserApp::new(
        size,
        services,
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(&start_url, &mut system, &mut presenter, |stats| {
        cycles += 1;
        page_ready.set(first_page_laid_out(stats));
        requested.lock().unwrap().len() >= 4 || cycles >= MAX_LOOP_CYCLES
    })
    .expect("browser loop runs");

    let mut urls = requested.lock().unwrap().clone();
    urls.sort();
    assert_eq!(
        urls,
        [
            "http://example.com/dir/css/site.css",
            "http://example.com/dir/img/a.png",
            "http://example.com/dir/index.html",
            "http://example.com/docs/page-b.html",
        ]
    );
}

/// Drives a full browser session against a single start URL whose response is
/// `response`, stopping once the loop has presented at least one frame.
fn navigate_once(start_url: &Url, response: HttpResponse) -> alloy::LoopStats {
    let transport = MockTransport::new().with_response(start_url.clone(), response);
    let mut system = HeadlessWindowSystem::new();
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    let attributes = WindowAttributes::new(WindowTitle::from("test"), size);
    system.create_window(&attributes).unwrap();

    let stats = BrowserApp::new(
        size,
        services(transport),
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(start_url, &mut system, &mut presenter, |stats| {
        stats.navigation_errors() >= 1
    })
    .expect("browser loop runs");

    assert!(
        presenter.last_frame().is_some(),
        "a frame must have been presented (the error card)"
    );
    stats
}

#[test]
fn navigating_to_an_empty_body_shows_the_error_card_not_a_blank_window() {
    let start_url = Url::parse("http://example.com/empty").unwrap();
    let empty_ok = HttpResponse::new(StatusCode::OK, HeaderMap::new(), network::Body::empty());

    let stats = navigate_once(&start_url, empty_ok);

    assert_eq!(
        stats.navigations(),
        0,
        "an empty body is not a rendered document"
    );
    assert_eq!(
        stats.navigation_errors(),
        1,
        "it must fall back to the error card"
    );
}

#[test]
fn navigating_to_a_204_shows_the_error_card() {
    let start_url = Url::parse("http://example.com/no-content").unwrap();
    let no_content = HttpResponse::new(
        StatusCode::new(204).unwrap(),
        HeaderMap::new(),
        network::Body::empty(),
    );

    let stats = navigate_once(&start_url, no_content);

    assert_eq!(stats.navigations(), 0);
    assert_eq!(stats.navigation_errors(), 1);
}

#[test]
fn navigating_to_a_non_utf8_body_shows_the_error_card() {
    let start_url = Url::parse("http://example.com/binary").unwrap();
    let binary = HttpResponse::new(
        StatusCode::OK,
        HeaderMap::new(),
        network::Body::from_bytes(vec![0xFF, 0xFE, 0x00, 0x9C]),
    );

    let stats = navigate_once(&start_url, binary);

    assert_eq!(stats.navigations(), 0);
    assert_eq!(stats.navigation_errors(), 1);
}

#[test]
fn a_loaded_page_names_the_window_after_its_title() {
    let start_url = Url::parse("http://example.com/titled.html").unwrap();
    let page = "<html><head><base href=\"/\"><title>x</title></head><body>hi</body></html>";
    let transport = MockTransport::new().with_response(start_url.clone(), text_response(page));
    let mut system = HeadlessWindowSystem::new();
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    system
        .create_window(&WindowAttributes::new(WindowTitle::from("alloy"), size))
        .unwrap();

    let mut cycles = 0_usize;
    let stats = BrowserApp::new(
        size,
        services(transport),
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(&start_url, &mut system, &mut presenter, |stats| {
        cycles += 1;
        first_page_laid_out(stats) || cycles >= MAX_LOOP_CYCLES
    })
    .expect("browser loop runs");

    assert_eq!(stats.navigations(), 1);
    assert_eq!(system.title(), Some(&WindowTitle::from("x")));
}

fn redirect_response(location: &str) -> HttpResponse {
    let mut headers = HeaderMap::new();
    headers.set(
        HeaderName::location(),
        HeaderValue::from_text(location).expect("valid header value"),
    );
    HttpResponse::new(
        StatusCode::new(302).unwrap(),
        headers,
        network::Body::empty(),
    )
}

fn png_response() -> HttpResponse {
    let size = graphics::SurfaceSize::new(4, 4).unwrap();
    let pixels = graphics::Framebuffer::filled(size, graphics::Color::rgb(0, 0, 0)).unwrap();
    HttpResponse::new(
        StatusCode::OK,
        HeaderMap::new(),
        network::Body::from_slice(&graphics::png::encode(&pixels)),
    )
}

#[test]
fn a_redirected_page_resolves_its_image_and_link_against_the_final_url() {
    let page = r#"<html><body>
        <a href="next" style="display: block; width: 100px; height: 50px;">Next</a>
        <img src="pic.png">
    </body></html>"#;
    let next = "<html><head><title>next</title></head><body>next</body></html>";
    let start = Url::parse("http://example.com/start").unwrap();
    let url = |path| start.join(path).unwrap();
    let transport = MockTransport::new()
        .with_response(start.clone(), redirect_response("/docs/page"))
        .with_response(url("/docs/page"), text_response(page))
        .with_response(url("/docs/pic.png"), png_response())
        .with_response(url("/docs/next"), text_response(next));
    let page_ready = Rc::new(Cell::new(false));
    let mut system = ClickWhenReadyWindowSystem::new(link_position(), Rc::clone(&page_ready));
    let mut presenter = RecordingPresenter::new();
    let size = window::SurfaceSize::new(200, 150).unwrap();
    system
        .create_window(&WindowAttributes::new(WindowTitle::from("test"), size))
        .unwrap();

    let mut cycles = 0_usize;
    let stats = BrowserApp::new(
        size,
        services(transport),
        compositor(),
        Keymap::for_host(platform::HostOs::Other),
    )
    .run_until(&start, &mut system, &mut presenter, |stats| {
        cycles += 1;
        page_ready.set(first_page_laid_out(stats) && stats.images_loaded() >= 1);
        stats.navigations() >= 2 || cycles >= MAX_LOOP_CYCLES
    })
    .expect("browser loop runs");

    assert_eq!(stats.images_loaded(), 1);
    assert_eq!(stats.navigations(), 2);
    assert_eq!(stats.navigation_errors(), 0);
    assert_eq!(system.inner.title(), Some(&WindowTitle::from("next")));
}
