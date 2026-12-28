//! Back and forward over `MockTransport`, counting what reaches the network
//! (#500).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alloy::infrastructure::{SessionClock, SleepPause, ThreadFetchExecutor};
use alloy::{BrowserApp, BrowserServices, initial_window_attributes, software_compositor};
use graphics::SyntheticFontProvider;
use network::{
    AllowAllPolicy, Body, HeaderMap, HeaderName, HeaderValue, HttpRequest, HttpResponse,
    HttpTransport, MockTransport, NetworkError, RequestPolicy, StatusCode, Url,
};
use platform::HostOs;
use ui::{Keymap, KeymapBinding};
use window::{KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers};

/// A [`MockTransport`] that remembers the path of every request.
struct Counting {
    served: MockTransport,
    asked: Arc<Mutex<Vec<String>>>,
}

impl HttpTransport for Counting {
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        let path = request.url().path().to_string();
        self.asked.lock().unwrap().push(path);
        self.served.execute(request, policy)
    }
}

fn url(path: &str) -> Url {
    Url::parse(&format!("http://example.com{path}")).unwrap()
}

fn response(body: &str, cache_control: Option<&str>) -> HttpResponse {
    let mut headers = HeaderMap::new();
    if let Some(value) = cache_control {
        headers.set(
            HeaderName::new("cache-control").unwrap(),
            HeaderValue::from_text(value).unwrap(),
        );
    }
    HttpResponse::new(StatusCode::OK, headers, Body::from_text(body))
}

fn web() -> MockTransport {
    let styled = r#"<link rel="stylesheet" href="/a.css"><p>a</p>"#;
    let private = r#"<link rel="stylesheet" href="/secret.css"><p>p</p>"#;
    MockTransport::new()
        .with_response(url("/a"), response(styled, None))
        .with_response(url("/a.css"), response("p { color: red }", None))
        .with_response(url("/b"), response("<p>b</p>", None))
        .with_response(url("/private"), response(private, None))
        .with_response(url("/secret.css"), response("p {}", Some("no-store")))
        .with_response(url("/live"), response("<p>l</p>", Some("no-store")))
}

struct Browser {
    app: BrowserApp<
        SyntheticFontProvider,
        ThreadFetchExecutor<Counting, AllowAllPolicy, alloy::infrastructure::PngImageDecoder>,
        SleepPause,
        graphics::SoftwareCpuBackend<SyntheticFontProvider>,
    >,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Browser {
    fn new() -> Self {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let transport = Counting {
            served: web(),
            asked: Arc::clone(&asked),
        };
        let (executor, inbox) = ThreadFetchExecutor::connected(transport, AllowAllPolicy::new());
        let fonts = Arc::new(SyntheticFontProvider::new());
        let services = BrowserServices::new(
            Arc::clone(&fonts),
            executor,
            inbox,
            SleepPause,
            Box::new(SessionClock::default()),
        );
        let bindings = [
            KeymapBinding::new("alt+left", "go_back"),
            KeymapBinding::new("alt+right", "go_forward"),
        ];
        let (keymap, refused) = Keymap::from_bindings(HostOs::Other, bindings);
        assert!(refused.is_empty(), "{refused:?}");
        let viewport = initial_window_attributes().unwrap().initial_size();
        let compositor = software_compositor(&fonts);
        Self {
            app: BrowserApp::new(viewport, services, compositor, keymap),
            asked,
        }
    }

    /// Applies results until `count` requests were sent in all and `sheets`
    /// style sheets absorbed.
    fn settle(&mut self, count: usize, navigations: usize, sheets: usize) {
        let started = Instant::now();
        loop {
            while let Some(result) = self.app.next_ready_fetch() {
                self.app.complete_fetch(result);
            }
            let stats = self.app.stats();
            if self.asked.lock().unwrap().len() >= count
                && stats.navigations() >= navigations
                && stats.stylesheets_loaded() >= sheets
            {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "no answer");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn press(&mut self, logical: LogicalKey, physical: KeyCode) {
        let key = KeyEvent::new(logical, physical, KeyState::Pressed)
            .with_modifiers(Modifiers::NONE.with_alt());
        self.app.handle_key(&key);
    }

    fn back(&mut self) {
        self.press(LogicalKey::ArrowLeft, KeyCode::ARROW_LEFT);
    }

    fn forward(&mut self) {
        self.press(LogicalKey::ArrowRight, KeyCode::ARROW_RIGHT);
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

#[test]
fn back_and_forward_to_complete_pages_send_nothing() {
    let mut browser = Browser::new();
    browser.app.navigate(url("/a"));
    browser.settle(2, 1, 1);
    browser.app.navigate(url("/b"));
    browser.settle(3, 2, 1);

    browser.back();
    browser.forward();

    assert_eq!(browser.asked(), ["/a", "/a.css", "/b"]);
}

#[test]
fn a_no_store_sheet_alone_is_asked_for_again() {
    let mut browser = Browser::new();
    browser.app.navigate(url("/private"));
    browser.settle(2, 1, 1);
    browser.app.navigate(url("/b"));
    browser.settle(3, 2, 1);

    browser.back();
    browser.settle(4, 2, 2);

    assert_eq!(
        browser.asked(),
        ["/private", "/secret.css", "/b", "/secret.css"]
    );
}

#[test]
fn a_no_store_document_is_asked_for_again() {
    let mut browser = Browser::new();
    browser.app.navigate(url("/live"));
    browser.settle(1, 1, 0);
    browser.app.navigate(url("/b"));
    browser.settle(2, 2, 0);

    browser.back();
    browser.settle(3, 3, 0);

    assert_eq!(browser.asked(), ["/live", "/b", "/live"]);
}
