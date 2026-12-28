//! Selecting, moving, undoing and scrolling in the address bar, through the
//! loop, over the block test font (#516).
#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use graphics::{
    AU_PER_PX, Au, FontProvider as _, FontRequest, FontSize, GlyphId, SyntheticFontProvider,
};
use platform::HostOs;
use window::{
    ButtonState, CursorIcon, HeadlessWindowSystem, KeyCode, KeyEvent, KeyState, LogicalKey,
    Modifiers, PhysicalPosition, PointerButton, RecordingPresenter, WindowEvent, WindowSystem as _,
};

use super::test_support::{TestApp, app_on, load, pump};
use crate::application::clock::Clock;
use crate::composition::initial_window_attributes;

const SHIFT: Modifiers = Modifiers::NONE.with_shift();
const CTRL: Modifiers = Modifiers::NONE.with_control();
/// Where the text starts: the box's margin and its padding.
const TEXT_LEFT: f64 = 114.0;
const BAR_Y: f64 = 20.0;
/// The address the loaded page leaves in the bar.
const ADDRESS: &str = "http://example.com/";

struct ManualClock(Rc<Cell<Duration>>);

impl Clock for ManualClock {
    fn elapsed(&self) -> Duration {
        self.0.get()
    }
}

struct Bar {
    system: HeadlessWindowSystem,
    presenter: RecordingPresenter,
    app: TestApp,
    time: Rc<Cell<Duration>>,
}

impl Bar {
    /// A loaded page under Linux key rules.
    fn new() -> Self {
        Self::on(HostOs::Other)
    }

    fn on(host: HostOs) -> Self {
        let attributes = initial_window_attributes().unwrap();
        let mut system = HeadlessWindowSystem::new();
        system.create_window(&attributes).unwrap();
        let mut presenter = RecordingPresenter::new();
        let mut app = app_on(host, attributes.initial_size());
        load(&mut app, "<html><body>hi</body></html>", ADDRESS);
        let time = Rc::new(Cell::new(Duration::ZERO));
        let mut app = app.with_clock(Box::new(ManualClock(Rc::clone(&time))));
        pump(&mut system, &mut presenter, &mut app);
        Self {
            system,
            presenter,
            app,
            time,
        }
    }

    /// A bar focused with Ctrl+L: everything selected.
    fn focused() -> Self {
        let mut bar = Self::new();
        bar.typed("l", KeyCode::KEY_L, CTRL);
        bar
    }

    /// [`Self::focused`] on `host`, by its own chord, with the caret at the end.
    fn at_the_end_on(host: HostOs, command: Modifiers) -> Self {
        let mut bar = Self::on(host);
        bar.typed("l", KeyCode::KEY_L, command);
        bar.key(LogicalKey::End, Modifiers::NONE);
        bar
    }

    fn pump(&mut self) {
        pump(&mut self.system, &mut self.presenter, &mut self.app);
    }

    fn key(&mut self, logical: LogicalKey, modifiers: Modifiers) {
        let event = KeyEvent::new(logical, KeyCode::UNIDENTIFIED, KeyState::Pressed)
            .with_modifiers(modifiers);
        self.system.schedule(WindowEvent::Key(event));
        self.pump();
    }

    fn typed(&mut self, letter: &str, physical: KeyCode, modifiers: Modifiers) {
        let text = window::InputText::new(letter).unwrap();
        let logical = LogicalKey::Character(text.clone());
        let event = KeyEvent::new(logical, physical, KeyState::Pressed)
            .with_modifiers(modifiers)
            .with_text(text);
        self.system.schedule(WindowEvent::Key(event));
        self.pump();
    }

    fn text_of(&mut self, text: &str) {
        for letter in text.chars() {
            self.typed(&letter.to_string(), KeyCode::UNIDENTIFIED, Modifiers::NONE);
        }
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.system.schedule(WindowEvent::PointerMoved {
            position: PhysicalPosition::new(x, y),
        });
        self.pump();
    }

    fn button(&mut self, state: ButtonState, modifiers: Modifiers) {
        self.system.schedule(WindowEvent::PointerButton {
            button: PointerButton::Left,
            state,
            modifiers,
        });
        self.pump();
    }

    fn click_at(&mut self, offset: u8) {
        self.move_to(x_of(offset), BAR_Y);
        self.button(ButtonState::Pressed, Modifiers::NONE);
        self.button(ButtonState::Released, Modifiers::NONE);
    }

    fn drag(&mut self, from: u8, to: u8) {
        self.move_to(x_of(from), BAR_Y);
        self.button(ButtonState::Pressed, Modifiers::NONE);
        self.move_to(x_of(to), BAR_Y);
        self.button(ButtonState::Released, Modifiers::NONE);
    }

    /// Lets the double-click window pass.
    fn wait(&self, time: Duration) {
        self.time.set(self.time.get().saturating_add(time));
    }

    fn text(&self) -> String {
        self.app.ui.omnibox().text().into_owned()
    }

    fn caret(&self) -> usize {
        let state = self.app.ui.omnibox().state();
        state.cursor_position().byte_offset()
    }

    fn selected(&self) -> Option<String> {
        let state = self.app.ui.omnibox().state();
        state.selected_text().map(std::borrow::Cow::into_owned)
    }
}

/// The window position of the gap before the character at `offset`.
fn x_of(offset: u8) -> f64 {
    let font = SyntheticFontProvider::new();
    let face = font.face(&FontRequest::default()).unwrap();
    let size = FontSize::new(Au::from_raw(16 * AU_PER_PX));
    let advance = font.advance(face, GlyphId::NOTDEF, size).unwrap();
    TEXT_LEFT + f64::from(offset) * f64::from(advance.raw()) / f64::from(AU_PER_PX)
}

#[test]
fn shift_and_the_word_key_select_by_character_and_by_word() {
    let mut bar = Bar::focused();
    bar.key(LogicalKey::End, Modifiers::NONE);

    bar.key(LogicalKey::ArrowLeft, SHIFT);
    bar.key(LogicalKey::ArrowLeft, SHIFT);
    assert_eq!(bar.selected().as_deref(), Some("m/"));
    bar.key(LogicalKey::ArrowLeft, CTRL.with_shift());
    assert_eq!(bar.selected().as_deref(), Some("com/"));
    bar.key(LogicalKey::Home, SHIFT);
    assert_eq!(bar.selected().as_deref(), Some(ADDRESS));
    bar.key(LogicalKey::ArrowRight, CTRL);
    assert_eq!((bar.caret(), bar.selected()), (4, None));
}

#[test]
fn the_word_key_deletes_a_word_each_way() {
    let mut bar = Bar::focused();
    bar.key(LogicalKey::End, Modifiers::NONE);

    bar.key(LogicalKey::Backspace, CTRL);
    assert_eq!(bar.text(), "http://example.");
    bar.key(LogicalKey::Home, Modifiers::NONE);
    bar.key(LogicalKey::Delete, CTRL);
    assert_eq!(bar.text(), "://example.");
}

#[test]
fn a_first_click_selects_everything_on_release_and_the_next_places_the_caret() {
    let mut bar = Bar::new();

    bar.move_to(x_of(3), BAR_Y);
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    assert_eq!(bar.selected(), None);
    bar.button(ButtonState::Released, Modifiers::NONE);
    assert_eq!(bar.selected().as_deref(), Some(ADDRESS));

    bar.wait(Duration::from_secs(1));
    bar.click_at(7);
    assert_eq!((bar.caret(), bar.selected()), (7, None));
}

#[test]
fn a_drag_selects_from_an_unfocused_bar_and_shift_click_extends() {
    let mut bar = Bar::new();

    bar.drag(7, 14);
    assert_eq!(bar.selected().as_deref(), Some("example"));

    bar.wait(Duration::from_secs(1));
    bar.move_to(x_of(18), BAR_Y);
    bar.button(ButtonState::Pressed, SHIFT);
    bar.button(ButtonState::Released, SHIFT);
    assert_eq!(bar.selected().as_deref(), Some("example.com"));
}

#[test]
fn a_double_click_selects_a_word_and_a_third_click_everything() {
    let mut bar = Bar::focused();
    bar.key(LogicalKey::End, Modifiers::NONE);

    bar.click_at(9);
    bar.click_at(9);
    assert_eq!(bar.selected().as_deref(), Some("example"));
    bar.click_at(9);
    assert_eq!(bar.selected().as_deref(), Some(ADDRESS));
}

#[test]
fn a_drag_after_a_double_click_selects_whole_words() {
    let mut bar = Bar::focused();
    bar.key(LogicalKey::End, Modifiers::NONE);
    bar.click_at(9);

    bar.button(ButtonState::Pressed, Modifiers::NONE);
    bar.move_to(x_of(16), BAR_Y);
    assert_eq!(bar.selected().as_deref(), Some("example.com"));
    bar.move_to(x_of(1), BAR_Y);
    assert_eq!(bar.selected().as_deref(), Some("http://example"));
}

#[test]
fn a_slow_second_click_is_only_a_click() {
    let mut bar = Bar::focused();
    bar.click_at(9);

    bar.wait(Duration::from_millis(401));
    bar.click_at(9);

    assert_eq!(bar.selected(), None);
}

#[test]
fn a_long_address_keeps_the_caret_in_the_box_and_a_held_drag_scrolls_on() {
    let mut bar = Bar::focused();
    bar.text_of(&"abcdefghij".repeat(10));
    let scroll = |bar: &Bar| bar.app.ui.omnibox().state().scroll();
    let at_the_end = scroll(&bar);
    assert!(at_the_end > Au::ZERO);
    bar.key(LogicalKey::Home, Modifiers::NONE);
    assert_eq!(scroll(&bar), Au::ZERO);

    bar.move_to(x_of(1), BAR_Y);
    bar.wait(Duration::from_secs(1));
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    // Just past the text, and well below the bar.
    let past = f64::from(bar.app.viewport.width()) - 15.0;
    bar.move_to(past, 500.0);
    let caret = bar.caret();
    let relayouts = bar.app.stats().relayouts();
    bar.wait(ui::HOLD_TICK);
    bar.pump();

    assert!(bar.caret() > caret, "the held drag did not go on");
    assert!(scroll(&bar) > Au::ZERO);
    assert_eq!(bar.app.stats().relayouts(), relayouts);
}

#[test]
fn undo_takes_back_a_run_of_typing_and_redo_makes_it_again() {
    let mut bar = Bar::focused();
    bar.text_of("abc");
    bar.key(LogicalKey::Backspace, CTRL);
    assert_eq!(bar.text(), "");

    bar.typed("z", KeyCode::KEY_Z, CTRL);
    assert_eq!(bar.text(), "abc");
    bar.typed("z", KeyCode::KEY_Z, CTRL);
    assert_eq!(bar.text(), ADDRESS);
    assert_eq!(bar.selected().as_deref(), Some(ADDRESS));
    bar.typed("y", KeyCode::KEY_Y, CTRL);
    assert_eq!(bar.text(), "abc");
    bar.typed("Z", KeyCode::KEY_Z, CTRL.with_shift());
    assert_eq!(bar.text(), "");
}

#[test]
fn moving_the_caret_ends_a_run_of_typing() {
    let mut bar = Bar::focused();
    bar.text_of("ab");
    bar.key(LogicalKey::ArrowLeft, Modifiers::NONE);
    bar.text_of("c");

    bar.typed("z", KeyCode::KEY_Z, CTRL);

    assert_eq!(bar.text(), "ab");
}

#[test]
fn there_is_nothing_to_undo_once_editing_ended() {
    let mut bar = Bar::focused();
    // Two steps: undoing only the last would not give the address back.
    bar.text_of("ab");
    bar.key(LogicalKey::ArrowLeft, Modifiers::NONE);
    bar.text_of("c");
    bar.key(LogicalKey::Escape, Modifiers::NONE);
    bar.typed("l", KeyCode::KEY_L, CTRL);

    bar.typed("z", KeyCode::KEY_Z, CTRL);

    assert_eq!(bar.text(), ADDRESS);
}

#[test]
fn the_pointer_is_a_text_cursor_over_the_bar_and_while_dragging_from_it() {
    let mut bar = Bar::new();

    bar.move_to(x_of(3), BAR_Y);
    assert_eq!(bar.system.cursor(), CursorIcon::Text);
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    bar.move_to(x_of(3), 300.0);
    assert_eq!(bar.system.cursor(), CursorIcon::Text);
    bar.button(ButtonState::Released, Modifiers::NONE);
    assert_eq!(bar.system.cursor(), CursorIcon::Default);
}

#[test]
fn windows_moves_and_deletes_forward_to_the_start_of_the_next_word() {
    let mut bar = Bar::at_the_end_on(HostOs::Windows, CTRL);
    bar.key(LogicalKey::ArrowLeft, CTRL);
    assert_eq!(bar.caret(), 15);

    bar.key(LogicalKey::Home, Modifiers::NONE);
    bar.key(LogicalKey::ArrowRight, CTRL);
    assert_eq!(bar.caret(), 7);
    bar.key(LogicalKey::Home, Modifiers::NONE);
    bar.key(LogicalKey::Delete, CTRL);
    assert_eq!(bar.text(), "example.com/");
    bar.typed("z", KeyCode::KEY_Z, CTRL);
    assert_eq!(bar.text(), ADDRESS);
}

#[test]
fn macos_works_by_word_with_option_and_goes_to_the_ends_and_undoes_with_command() {
    let option = Modifiers::NONE.with_alt();
    let command = Modifiers::NONE.with_super_key();
    let mut bar = Bar::at_the_end_on(HostOs::MacOs, command);

    bar.key(LogicalKey::ArrowLeft, command);
    assert_eq!(bar.caret(), 0);
    bar.key(LogicalKey::ArrowRight, option);
    assert_eq!(bar.caret(), 4);
    bar.key(LogicalKey::ArrowRight, command.with_shift());
    assert_eq!(bar.selected().as_deref(), Some("://example.com/"));
    bar.key(LogicalKey::ArrowRight, Modifiers::NONE);
    bar.key(LogicalKey::Backspace, CTRL);
    assert_eq!(bar.text(), ADDRESS, "Ctrl is not the word key on macOS");
    bar.key(LogicalKey::Backspace, option);
    assert_eq!(bar.text(), "http://example.");
    bar.typed("z", KeyCode::KEY_Z, command);
    assert_eq!(bar.text(), ADDRESS);
    bar.typed("z", KeyCode::KEY_Z, command.with_shift());
    assert_eq!(bar.text(), "http://example.");
}

#[test]
fn typing_while_the_focusing_click_is_held_is_not_selected_by_the_release() {
    let mut bar = Bar::new();
    bar.move_to(x_of(3), BAR_Y);
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    bar.text_of("abc");

    bar.button(ButtonState::Released, Modifiers::NONE);
    bar.text_of("d");

    assert_eq!(bar.text(), "httabcdp://example.com/");
}

#[test]
fn a_caret_key_ends_the_focusing_click_even_where_it_moves_nothing() {
    let mut bar = Bar::new();
    bar.move_to(x_of(19), BAR_Y);
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    bar.key(LogicalKey::End, Modifiers::NONE);

    bar.button(ButtonState::Released, Modifiers::NONE);

    assert_eq!(bar.selected(), None);
}

#[test]
fn a_drag_stops_selecting_once_escape_took_the_focus() {
    let mut bar = Bar::focused();
    bar.move_to(x_of(3), BAR_Y);
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    bar.key(LogicalKey::Escape, Modifiers::NONE);

    bar.move_to(x_of(9), BAR_Y);

    assert_eq!(bar.selected(), None);
}

#[test]
fn a_drag_stops_selecting_once_a_key_edited_the_bar() {
    let mut bar = Bar::focused();
    bar.key(LogicalKey::End, Modifiers::NONE);
    bar.move_to(x_of(3), BAR_Y);
    bar.wait(Duration::from_secs(1));
    bar.button(ButtonState::Pressed, Modifiers::NONE);
    bar.move_to(x_of(7), BAR_Y);
    bar.text_of("x");

    bar.move_to(x_of(12), BAR_Y);

    assert_eq!(
        (bar.text().as_str(), bar.selected()),
        ("httxexample.com/", None)
    );
}
