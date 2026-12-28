//! Back and forward through the event loop, headless (#372), and the history
//! kept across restarts (#501).
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use browser::{SavedHistories, ScrollOffset, SessionHistory};
use network::Url;
use window::{
    HeadlessWindowSystem, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers, PointerButton,
    RecordingPresenter, ScrollDelta, ScrollMovement, SurfaceSize, WindowEvent, WindowSystem as _,
};

use super::test_support::{FakeWeb, TestApp, app_over, load, pump};
use crate::application::ports::HistoryKeeper;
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

/// Records what a session asks to keep.
#[derive(Clone, Default)]
struct Kept {
    changes: Rc<RefCell<Vec<SessionHistory>>>,
    closed: Rc<RefCell<Option<SessionHistory>>>,
}

impl HistoryKeeper for Kept {
    fn keep(&self, history: SessionHistory) {
        self.changes.borrow_mut().push(history);
    }

    fn close(self: Box<Self>, history: SessionHistory) {
        *self.closed.borrow_mut() = Some(history);
    }
}

fn saved_history() -> SessionHistory {
    let text = "alloy-history 1\nactive 0\nhistory 1\n\
                entry 1 - -\thttp://example.com/a\t\n\
                entry 2 - -\thttp://example.com/b\t\nend\n";
    let saved = SavedHistories::decode(text.as_bytes()).unwrap();
    saved.active().unwrap().clone()
}

/// A window with nothing loaded yet, that closes after `events`.
fn window_closing() -> (HeadlessWindowSystem, RecordingPresenter) {
    let (mut system, presenter) = headless_window();
    system.schedule(WindowEvent::CloseRequested);
    (system, presenter)
}

fn headless_window() -> (HeadlessWindowSystem, RecordingPresenter) {
    let mut system = HeadlessWindowSystem::new();
    system
        .create_window(&initial_window_attributes().unwrap())
        .unwrap();
    (system, RecordingPresenter::new())
}

fn shown_address(history: &SessionHistory) -> Url {
    history.current().unwrap().address().clone()
}

#[test]
fn a_resumed_session_opens_the_saved_page_and_closes_with_the_history() {
    let kept = Kept::default();
    let mut app = app_over(web(), viewport()).with_history(Box::new(kept.clone()), saved_history());
    let (mut system, mut presenter) = window_closing();

    app.resume(&mut system, &mut presenter).unwrap();

    let closed = kept.closed.borrow().clone().unwrap();
    assert_eq!(shown_address(&closed), url("b"));
    assert_eq!(closed.entries().len(), 2);
}

#[test]
fn closing_saves_where_the_page_on_screen_was_scrolled_to() {
    let kept = Kept::default();
    let mut app = app_over(web(), viewport()).with_history(Box::new(kept.clone()), saved_history());
    let (mut system, mut presenter) = headless_window();
    let tall = "<body style='margin:0'><div style='height:4000px'>tall</div></body>";
    load(&mut app, tall, "http://example.com/tall");
    app.render(&mut presenter);
    system.schedule(WindowEvent::Scroll {
        delta: ScrollDelta::Pixels(ScrollMovement::new(0.0, 120.0).unwrap()),
        modifiers: Modifiers::NONE,
    });
    pump(&mut system, &mut presenter, &mut app);
    let scrolled = app.browsing.scroll_offset();
    assert_ne!(scrolled, ScrollOffset::default());

    system.schedule(WindowEvent::CloseRequested);
    app.serve(&mut system, &mut presenter, |_| false).unwrap();

    let closed = kept.closed.borrow().clone().unwrap();
    assert_eq!(closed.current().unwrap().offset(), Some(scrolled));
}

#[test]
fn an_address_opened_over_a_saved_history_is_kept_when_it_lands() {
    let kept = Kept::default();
    let mut app = app_over(web(), viewport()).with_history(Box::new(kept.clone()), saved_history());
    let (mut system, mut presenter) = window_closing();

    app.navigate(url("a"));
    pump(&mut system, &mut presenter, &mut app);

    let changes = kept.changes.borrow();
    assert_eq!(changes.len(), 1);
    assert_eq!(shown_address(&changes[0]), url("a"));
    assert_eq!(changes[0].entries().len(), 3);
}
