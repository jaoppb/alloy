//! The back, forward and reload buttons through the event loop, headless
//! (#499).
#![allow(clippy::unwrap_used)]

use network::Url;
use ui::{ButtonAction, NavigationButton};
use window::{
    ButtonState, HeadlessWindowSystem, Modifiers, PhysicalPosition, PointerButton,
    RecordingPresenter, WindowEvent, WindowSystem as _,
};

use super::test_support::{FakeWeb, TestApp, app_over, pump};
use crate::composition::initial_window_attributes;

const BACK: f64 = 22.0;
const FORWARD: f64 = 52.0;
const RELOAD: f64 = 82.0;

struct Browser {
    system: HeadlessWindowSystem,
    presenter: RecordingPresenter,
    app: TestApp,
}

impl Browser {
    fn new() -> Self {
        let attributes = initial_window_attributes().unwrap();
        let mut system = HeadlessWindowSystem::new();
        system.create_window(&attributes).unwrap();
        let web = FakeWeb::new()
            .with_page(url("a"), "<p>a</p>")
            .with_page(url("b"), "<p>b</p>")
            .with_silent_page(url("never"));
        Self {
            system,
            presenter: RecordingPresenter::new(),
            app: app_over(web, attributes.initial_size()),
        }
    }

    fn visit(&mut self, path: &str) {
        self.app.navigate(url(path));
        self.settle();
    }

    fn send(&mut self, event: WindowEvent) {
        self.system.schedule(event);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..2 {
            pump(&mut self.system, &mut self.presenter, &mut self.app);
        }
    }

    fn point_at(&mut self, x: f64) {
        self.send(WindowEvent::PointerMoved {
            position: PhysicalPosition::new(x, 20.0),
        });
    }

    fn click(&mut self, x: f64) {
        self.point_at(x);
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.send(WindowEvent::PointerButton {
                button: PointerButton::Left,
                state,
                modifiers: Modifiers::NONE,
            });
        }
    }

    fn offered(&self, button: NavigationButton) -> Option<ButtonAction> {
        self.app.ui.navigation().action(button)
    }

    fn shown(&self) -> Option<Url> {
        let document = self.app.browsing.document();
        document.and_then(browser::Document::url).cloned()
    }
}

fn url(path: &str) -> Url {
    Url::parse(&format!("http://example.com/{path}")).unwrap()
}

#[test]
fn the_buttons_follow_the_history_as_pages_land() {
    let mut browser = Browser::new();
    browser.settle();
    for button in NavigationButton::ALL {
        assert_eq!(browser.offered(button), None);
    }

    browser.visit("a");
    assert_eq!(browser.offered(NavigationButton::Back), None);
    assert_eq!(
        browser.offered(NavigationButton::Reload),
        Some(ButtonAction::Reload)
    );
    browser.visit("b");
    assert_eq!(
        browser.offered(NavigationButton::Back),
        Some(ButtonAction::Back)
    );
    assert_eq!(browser.offered(NavigationButton::Forward), None);
}

#[test]
fn clicks_go_back_forward_and_reload() {
    let mut browser = Browser::new();
    browser.visit("a");
    browser.visit("b");

    browser.click(BACK);
    assert_eq!(browser.shown(), Some(url("a")));
    assert_eq!(browser.app.ui.omnibox().text(), url("a").to_string());

    browser.click(FORWARD);
    assert_eq!(browser.shown(), Some(url("b")));

    let loaded = browser.app.stats().navigations();
    browser.click(RELOAD);
    assert_eq!(browser.app.stats().navigations(), loaded + 1);
}

#[test]
fn a_loading_page_offers_stop_and_a_click_on_it_keeps_the_page_shown() {
    let mut browser = Browser::new();
    browser.visit("a");
    browser.visit("never");
    assert_eq!(
        browser.offered(NavigationButton::Reload),
        Some(ButtonAction::Stop)
    );

    browser.click(RELOAD);

    assert_eq!(browser.shown(), Some(url("a")));
    assert_eq!(browser.app.ui.omnibox().text(), url("a").to_string());
    assert_eq!(
        browser.offered(NavigationButton::Reload),
        Some(ButtonAction::Reload)
    );
}

#[test]
fn hovering_and_holding_a_button_repaints_without_a_relayout() {
    let mut browser = Browser::new();
    browser.visit("a");
    browser.visit("b");
    let relayouts = browser.app.stats().relayouts();
    let presented = browser.presenter.present_count();

    browser.point_at(BACK);
    let hovered = browser.presenter.present_count();
    assert!(hovered > presented, "the hover is drawn");
    browser.send(WindowEvent::PointerButton {
        button: PointerButton::Left,
        state: ButtonState::Pressed,
        modifiers: Modifiers::NONE,
    });
    assert!(
        browser.presenter.present_count() > hovered,
        "so is the press"
    );
    browser.send(WindowEvent::PointerLeft);

    assert_eq!(browser.app.stats().relayouts(), relayouts);
}
