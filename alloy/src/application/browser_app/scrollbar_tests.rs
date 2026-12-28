//! The scrollbar through the pump: its strip beside the page, what a press on
//! it scrolls, and that none of it lays anything out (#468).
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use graphics::golden::assert_matches_golden;
use graphics::{Au, Framebuffer, SurfaceSize};
use network::Url;
use region::ScrollAxis::{Horizontal, Vertical};
use ui::UiHitTarget;
use window::{
    ButtonState, HeadlessWindowSystem, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers,
    PhysicalPosition, PointerButton, RecordingPresenter, ScrollDelta, ScrollMovement,
    WindowAttributes, WindowEvent, WindowSystem as _, WindowTitle,
};

use super::test_support::{FakeWeb, TestApp, app_over, load, pump};
use crate::application::clock::Clock;
use crate::composition::initial_window_attributes;

const TALL: &str = "<body style='margin:0'><div style='height:3000px;background:#0a0'></div>";
const SHORT: &str = "<body style='margin:0'><div style='height:30px;background:#0a0'></div>";

struct ManualClock(Rc<Cell<Duration>>);

impl Clock for ManualClock {
    fn elapsed(&self) -> Duration {
        self.0.get()
    }
}

struct Window {
    system: HeadlessWindowSystem,
    presenter: RecordingPresenter,
    app: TestApp,
    time: Rc<Cell<Duration>>,
    width: u32,
    height: u32,
}

impl Window {
    fn showing(markup: &str) -> Self {
        let attributes = initial_window_attributes().unwrap();
        Self::sized(markup, attributes.initial_size())
    }

    fn sized(markup: &str, size: window::SurfaceSize) -> Self {
        let attributes = WindowAttributes::new(WindowTitle::from("alloy"), size);
        let mut system = HeadlessWindowSystem::new();
        system.create_window(&attributes).unwrap();
        let time = Rc::new(Cell::new(Duration::ZERO));
        let mut app =
            app_over(FakeWeb::new(), size).with_clock(Box::new(ManualClock(Rc::clone(&time))));
        load(&mut app, markup, "http://example.com/");
        let mut window = Self {
            system,
            presenter: RecordingPresenter::new(),
            app,
            time,
            width: size.width(),
            height: size.height(),
        };
        window.pump();
        window.pump();
        window
    }

    fn pump(&mut self) {
        pump(&mut self.system, &mut self.presenter, &mut self.app);
    }

    fn send(&mut self, event: WindowEvent) {
        self.system.schedule(event);
        self.pump();
    }

    fn move_to(&mut self, x: u32, y: u32) {
        let position = PhysicalPosition::new(f64::from(x), f64::from(y));
        self.send(WindowEvent::PointerMoved { position });
    }

    fn button(&mut self, state: ButtonState) {
        self.send(WindowEvent::PointerButton {
            button: PointerButton::Left,
            state,
            modifiers: Modifiers::NONE,
        });
    }

    /// The middle of the vertical strip's width.
    fn strip(&self) -> u32 {
        self.width - 7
    }

    fn pixel(&self, x: u32, y: u32) -> u32 {
        let frame = self.presenter.last_frame().unwrap();
        let index = usize::try_from(y * self.width + x).unwrap();
        frame.pixels()[index]
    }

    fn frame(&self) -> Framebuffer {
        let view = self.presenter.last_frame().unwrap();
        let bytes = view
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let [alpha, red, green, blue] = pixel.to_be_bytes();
                [red, green, blue, alpha]
            })
            .collect();
        let size = SurfaceSize::new(view.width(), view.height()).unwrap();
        Framebuffer::from_rgba8(size, bytes).unwrap()
    }

    fn scroll_key(&mut self, key: LogicalKey) {
        self.send(WindowEvent::Key(KeyEvent::new(
            key,
            KeyCode::UNIDENTIFIED,
            KeyState::Pressed,
        )));
    }

    fn offset(&self) -> Au {
        self.app.browsing.scroll_offset().snapped().y()
    }

    /// Where the bar on screen says the page is.
    fn shown_offset(&self) -> Au {
        let shown = self.app.ui_tree.content_scroll();
        shown.axis(Vertical).unwrap().offset()
    }

    fn end(&self) -> Au {
        let shown = self.app.ui_tree.content_scroll();
        shown.axis(Vertical).unwrap().end()
    }
}

fn au(pixels: u32) -> Au {
    Au::from_surface_length(pixels).unwrap()
}

#[test]
fn a_long_page_is_laid_out_beside_the_strip_and_never_under_it() {
    let window = Window::showing(TALL);

    let shown = window.app.ui_tree.content_scroll();

    let vertical = shown.axis(Vertical).expect("a bar");
    assert_eq!(vertical.visible(), au(window.height - 42));
    assert_eq!(shown.axis(Horizontal), None);
    let green = window.pixel(window.width - 16, 100);
    assert_ne!(window.pixel(window.width - 15, 100), green);
    assert_eq!(window.app.stats().relayouts(), 1);
}

#[test]
fn a_page_that_fits_has_no_bar_and_keeps_the_whole_width() {
    let window = Window::showing(SHORT);

    assert_eq!(window.app.ui_tree.scrollbars().map(|_| ()), None);
    assert_eq!(window.pixel(window.width - 1, 50), window.pixel(10, 50));
}

#[test]
fn overflow_on_the_viewport_decides_whether_a_bar_shows() {
    let hidden = Window::showing("<body style='overflow:hidden'><div style='height:3000px'></div>");
    let always = Window::showing("<body style='overflow:scroll'><p>fits</p>");

    assert_eq!(hidden.app.ui_tree.scrollbars().map(|_| ()), None);
    let shown = always.app.ui_tree.content_scroll();
    assert!(shown.axis(Vertical).is_some() && shown.axis(Horizontal).is_some());
}

#[test]
fn dragging_the_handle_scrolls_outside_the_strip_without_a_relayout() {
    let mut window = Window::showing(TALL);
    let top = window.pixel(window.strip(), 42 + 17);

    window.move_to(window.strip(), 42 + 20);
    window.button(ButtonState::Pressed);
    window.move_to(10, window.height + 500);

    assert_eq!(window.offset(), window.end());
    assert_ne!(window.pixel(window.strip(), 42 + 17), top);
    window.button(ButtonState::Released);
    window.move_to(window.strip(), 42 + 20);
    assert_eq!(window.offset(), window.end());
    assert_eq!(window.app.stats().relayouts(), 1);
}

#[test]
fn a_click_on_the_track_jumps_and_keeps_the_address_being_typed() {
    let mut window = Window::showing(TALL);
    window.move_to(200, 20);
    window.button(ButtonState::Pressed);
    window.button(ButtonState::Released);

    let middle = 42 + (window.height - 42) / 2;
    window.move_to(window.strip(), middle);
    window.button(ButtonState::Pressed);

    let half = window.end().raw() / 2;
    let off = window.offset().raw().abs_diff(half);
    assert!(off < au(10).raw().unsigned_abs(), "{off}");
    assert!(window.app.ui.omnibox().is_focused());
    assert_eq!(
        window.app.ui.pointer_held_on(),
        Some(UiHitTarget::Scrollbar)
    );
}

#[test]
fn a_held_arrow_steps_at_once_and_again_after_the_delay() {
    let mut window = Window::showing(TALL);

    window.move_to(window.strip(), window.height - 7);
    window.button(ButtonState::Pressed);
    assert_eq!(window.offset(), au(40));

    for tick in 1..=6 {
        window.time.set(ui::HOLD_TICK * tick);
        window.pump();
    }

    assert_eq!(window.offset(), au(80));
}

#[test]
fn the_wheel_over_the_strip_scrolls_the_page() {
    let mut window = Window::showing(TALL);
    window.move_to(window.strip(), 200);

    window.send(WindowEvent::Scroll {
        delta: ScrollDelta::Pixels(ScrollMovement::new(0.0, 100.0).unwrap()),
        modifiers: Modifiers::NONE,
    });

    assert_eq!(window.offset(), au(100));
}

#[test]
fn hovering_lights_the_handle_until_the_pointer_leaves_the_window() {
    let mut window = Window::showing(TALL);
    let x = window.strip();
    let resting = window.pixel(x, 42 + 20);

    window.move_to(x, 42 + 20);
    let hovered = window.pixel(x, 42 + 20);
    window.send(WindowEvent::PointerLeft);

    assert_ne!(hovered, resting);
    assert_eq!(window.pixel(x, 42 + 20), resting);
}

#[test]
fn the_bar_follows_keys_section_jumps_and_going_back() {
    let mut window = Window::showing(
        "<div style='height:900px'></div><h2 id=s>s</h2><div style='height:2000px'></div>",
    );
    let end = window.end();

    window.send(WindowEvent::Key(KeyEvent::new(
        LogicalKey::End,
        KeyCode::UNIDENTIFIED,
        KeyState::Pressed,
    )));
    assert_eq!((window.offset(), window.shown_offset()), (end, end));

    window
        .app
        .navigate(Url::parse("http://example.com/#s").unwrap());
    window.pump();
    let section = window.offset();
    assert_ne!(section, end);
    assert_eq!(window.shown_offset(), section);

    window.send(WindowEvent::PointerButton {
        button: PointerButton::Back,
        state: ButtonState::Pressed,
        modifiers: Modifiers::NONE,
    });
    assert_eq!((window.offset(), window.shown_offset()), (end, end));
}

#[test]
fn a_drag_goes_on_across_a_resize() {
    let mut window = Window::showing(TALL);
    window.move_to(window.strip(), 42 + 20);
    window.button(ButtonState::Pressed);
    let smaller = window::SurfaceSize::new(window.width, window.height - 200).unwrap();

    window.send(WindowEvent::Resized(smaller));
    window.move_to(window.strip(), window.height);

    assert_eq!(window.offset(), window.end());
    assert_eq!(window.shown_offset(), window.end());
}

/// The vertical bar scrolls and the horizontal one has nothing to, so that the
/// frame has enabled and disabled arrows, both directions of each and the
/// corner between the strips.
#[test]
fn both_bars_of_a_small_window_match_the_golden() {
    let size = window::SurfaceSize::new(320, 120).unwrap();

    let window = Window::sized(
        "<body style='margin:0;overflow:scroll'><div style='height:300px;background:#0a0'></div>",
        size,
    );

    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/scrollbars.png");
    assert_matches_golden(&window.frame(), golden.as_ref());
}

#[test]
fn a_page_step_leaves_out_the_rows_under_the_bottom_strip() {
    let mut window =
        Window::showing("<body style='margin:0'><div style='width:3000px;height:3000px'></div>");
    let shown = window.app.ui_tree.content_scroll();
    assert!(shown.axis(Horizontal).is_some());
    let visible = shown.axis(Vertical).unwrap().visible();
    assert!(visible < au(window.height - 42));

    window.scroll_key(LogicalKey::PageDown);

    assert_eq!(window.offset(), visible.saturating_sub(au(40)));
}

#[test]
fn the_wheel_over_a_navigation_button_scrolls_nothing() {
    let mut window = Window::showing(TALL);
    window.move_to(22, 20);

    window.send(WindowEvent::Scroll {
        delta: ScrollDelta::Pixels(ScrollMovement::new(0.0, 100.0).unwrap()),
        modifiers: Modifiers::NONE,
    });

    assert_eq!(window.offset(), Au::ZERO);
}
