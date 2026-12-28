//! Back and forward through the event loop, headless (#372).
#![allow(clippy::unwrap_used)]

use network::Url;
use window::{
    HeadlessWindowSystem, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers, PointerButton,
    RecordingPresenter, SurfaceSize, WindowEvent, WindowSystem as _,
};

use super::test_support::{FakeWeb, TestApp, app_over, load, pump};
use crate::composition::initial_window_attributes;

struct Browser {
    system: HeadlessWindowSystem,
    presenter: RecordingPresenter,
    app: TestApp,
}

impl Browser {
    /// A window showing A, then B.
    fn after_a_then_b() -> Self {
        let attributes = initial_window_attributes().unwrap();
        let mut system = HeadlessWindowSystem::new();
        system.create_window(&attributes).unwrap();
        let mut browser = Self {
            system,
            presenter: RecordingPresenter::new(),
            app: app_over(web(), viewport()),
        };
        load(&mut browser.app, "<p>start</p>", "http://example.com/start");
        browser.app.navigate(url("a"));
        browser.settle();
        browser.app.navigate(url("b"));
        browser.settle();
        browser
    }

    fn send(&mut self, event: WindowEvent) {
        self.system.schedule(event);
        self.settle();
    }

    /// One pump takes the input, the next the fetch it asked for.
    fn settle(&mut self) {
        for _ in 0..2 {
            pump(&mut self.system, &mut self.presenter, &mut self.app);
        }
    }

    fn shown(&self) -> Url {
        self.app
            .browsing
            .document()
            .and_then(browser::Document::url)
            .cloned()
            .unwrap()
    }
}

fn viewport() -> SurfaceSize {
    initial_window_attributes().unwrap().initial_size()
}

fn url(path: &str) -> Url {
    Url::parse(&format!("http://example.com/{path}")).unwrap()
}

fn web() -> FakeWeb {
    FakeWeb::new()
        .with_page(url("a"), "<p>a</p>")
        .with_page(url("b"), "<p>b</p>")
}

fn button(button: PointerButton) -> WindowEvent {
    WindowEvent::PointerButton {
        button,
        state: window::ButtonState::Pressed,
        modifiers: Modifiers::NONE,
    }
}

fn alt(logical: LogicalKey, physical: KeyCode) -> WindowEvent {
    let event = KeyEvent::new(logical, physical, KeyState::Pressed);
    WindowEvent::Key(event.with_modifiers(Modifiers::NONE.with_alt()))
}

#[test]
fn f5_reloads_the_page_shown() {
    let mut browser = Browser::after_a_then_b();
    let loaded = browser.app.stats().navigations();
    let f5 = LogicalKey::Function(window::FunctionKey::new(5).unwrap());

    browser.send(WindowEvent::Key(KeyEvent::new(
        f5,
        KeyCode::F5,
        KeyState::Pressed,
    )));

    assert_eq!(browser.shown(), url("b"));
    assert_eq!(browser.app.stats().navigations(), loaded + 1);
    assert_eq!(browser.app.browsing.history().current_index(), Some(2));
}

#[test]
fn mouse_buttons_go_back_and_forward_and_the_address_bar_follows() {
    let mut browser = Browser::after_a_then_b();

    browser.send(button(PointerButton::Back));
    assert_eq!(browser.shown(), url("a"));
    assert_eq!(browser.app.ui.omnibox().text(), url("a").to_string());

    browser.send(button(PointerButton::Forward));
    assert_eq!(browser.shown(), url("b"));
    assert_eq!(browser.app.ui.omnibox().text(), url("b").to_string());
}

#[test]
fn the_history_keys_of_the_host_go_back_and_forward() {
    let mut browser = Browser::after_a_then_b();
    browser.app.reload_keymap(&KeysOfLinux);

    browser.send(alt(LogicalKey::ArrowLeft, KeyCode::ARROW_LEFT));
    assert_eq!(browser.shown(), url("a"));

    browser.send(alt(LogicalKey::ArrowRight, KeyCode::ARROW_RIGHT));
    assert_eq!(browser.shown(), url("b"));
}

/// The bindings named outright, so the test does not depend on the host that
/// runs it.
struct KeysOfLinux;

impl crate::application::ports::KeymapSource for KeysOfLinux {
    fn bindings(&self) -> Vec<ui::KeymapBinding> {
        vec![
            ui::KeymapBinding::new("alt+left", "go_back"),
            ui::KeymapBinding::new("alt+right", "go_forward"),
        ]
    }
}
