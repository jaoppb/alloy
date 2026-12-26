//! Copy, cut, paste and select all through the event loop, over the headless
//! reference clipboard (#498).
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use clipboard::{Clipboard, ClipboardError, ClipboardText, MemoryClipboard};
use ui::{CutRequest, EditTicket, UiEffect, UiEffects};
use window::{
    HeadlessWindowSystem, InputText, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers,
    RecordingPresenter, WindowEvent, WindowSystem as _,
};

use super::test_support::{TestApp, load, loaded_window, pump};
use crate::application::clipboard_access::{ClipboardAccess, ClipboardReply};
use crate::composition::initial_window_attributes;

const PAGE: &str = "http://example.com/";

/// The reference clipboard behind the loop's port. Reads and cuts are answered
/// when the test says so, standing in for the program that owns the clipboard.
#[derive(Clone, Default)]
struct HeldAnswers {
    held: MemoryClipboard,
    asked: Rc<RefCell<VecDeque<EditTicket>>>,
    cuts: Rc<RefCell<VecDeque<CutRequest>>>,
    ready: Rc<RefCell<VecDeque<ClipboardReply>>>,
    refuses: bool,
}

impl HeldAnswers {
    fn holding(text: &str) -> Self {
        let mut clipboard = Self::default();
        clipboard
            .held
            .write_text(&ClipboardText::new(text))
            .unwrap();
        clipboard
    }

    fn contents(&self) -> Option<String> {
        self.held.held().map(|text| text.as_str().to_owned())
    }

    /// A clipboard holding `text` whose owner refuses to give it up.
    fn occupied(text: &str) -> Self {
        Self {
            refuses: true,
            ..Self::holding(text)
        }
    }

    /// The owner answers every cut, then every read, asked so far.
    fn answer(&self) {
        self.answer_cuts();
        let mut reader = self.held.clone();
        for ticket in self.asked.borrow_mut().drain(..) {
            let outcome = reader.read_text();
            self.ready
                .borrow_mut()
                .push_back(ClipboardReply::Paste { ticket, outcome });
        }
    }

    fn answer_cuts(&self) {
        for cut in self.cuts.borrow_mut().drain(..) {
            let outcome = if self.refuses {
                Err(ClipboardError::Failed {
                    reason: "occupied".to_owned(),
                })
            } else {
                self.held.clone().write_text(cut.text())
            };
            self.ready
                .borrow_mut()
                .push_back(ClipboardReply::Cut { cut, outcome });
        }
    }
}

impl ClipboardAccess for HeldAnswers {
    fn copy(&self, text: ClipboardText) -> Result<(), ClipboardError> {
        self.held.clone().write_text(&text)
    }

    fn request_cut(&self, cut: CutRequest) -> Result<(), ClipboardError> {
        self.cuts.borrow_mut().push_back(cut);
        Ok(())
    }

    fn request_paste(&self, ticket: EditTicket) {
        self.asked.borrow_mut().push_back(ticket);
    }

    fn next_reply(&self) -> Option<ClipboardReply> {
        self.ready.borrow_mut().pop_front()
    }
}

/// A loaded window over a clipboard the test holds on to.
struct Session {
    system: HeadlessWindowSystem,
    presenter: RecordingPresenter,
    app: TestApp,
    clipboard: HeldAnswers,
}

impl Session {
    fn over(clipboard: HeldAnswers) -> Self {
        let (system, presenter, app) = loaded_window();
        let app = app.with_clipboard(Box::new(clipboard.clone()));
        let mut session = Self {
            system,
            presenter,
            app,
            clipboard,
        };
        session.settle();
        session
    }

    /// A session with the address bar focused and its text selected.
    fn editing(clipboard: HeldAnswers) -> Self {
        let mut session = Self::over(clipboard);
        session.ctrl("l");
        session
    }

    fn settle(&mut self) {
        pump(&mut self.system, &mut self.presenter, &mut self.app);
    }

    fn press(&mut self, logical: LogicalKey, typed: Option<&str>, modifiers: Modifiers) {
        let event = KeyEvent::new(logical, KeyCode::UNIDENTIFIED, KeyState::Pressed)
            .with_modifiers(modifiers);
        let event = match typed {
            Some(typed) => event.with_text(InputText::new(typed).unwrap()),
            None => event,
        };
        self.system.schedule(WindowEvent::Key(event));
        self.settle();
    }

    fn character(&mut self, letter: &str, modifiers: Modifiers) {
        let logical = LogicalKey::Character(InputText::new(letter).unwrap());
        self.press(logical, Some(letter), modifiers);
    }

    fn ctrl(&mut self, letter: &str) {
        self.character(letter, Modifiers::NONE.with_control());
    }

    fn named(&mut self, logical: LogicalKey) {
        self.press(logical, None, Modifiers::NONE);
    }

    fn shift(&mut self, logical: LogicalKey) {
        self.press(logical, None, Modifiers::NONE.with_shift());
    }

    fn answer(&mut self) {
        self.clipboard.answer();
        self.settle();
    }

    fn text(&self) -> String {
        self.app.ui.omnibox().text().into_owned()
    }
}

#[test]
fn a_paste_replaces_the_selected_address_and_never_relayouts() {
    let mut session = Session::editing(HeldAnswers::holding("example.org/a"));
    let relayouts = session.app.stats().relayouts();

    session.ctrl("v");
    assert_eq!(session.text(), PAGE, "nothing is pasted before the answer");
    session.answer();

    assert_eq!(session.text(), "example.org/a");
    assert_eq!(session.app.stats().relayouts(), relayouts);
}

#[test]
fn a_paste_is_inserted_at_the_caret() {
    let mut session = Session::editing(HeldAnswers::holding("www."));
    session.named(LogicalKey::Home);
    for _ in 0.."http://".len() {
        session.named(LogicalKey::ArrowRight);
    }

    session.ctrl("v");
    session.answer();

    assert_eq!(session.text(), "http://www.example.com/");
}

#[test]
fn shift_insert_pastes_and_two_pastes_in_a_row_both_land() {
    let mut session = Session::editing(HeldAnswers::holding("ab"));
    let shift = Modifiers::NONE.with_shift();

    session.press(LogicalKey::Insert, None, shift);
    session.ctrl("v");
    session.answer();

    assert_eq!(session.text(), "abab");
}

#[test]
fn pasted_text_is_cleaned() {
    let mut session = Session::editing(HeldAnswers::holding(" example.org/\n\u{202e}a\t "));

    session.ctrl("v");
    session.answer();

    assert_eq!(session.text(), "example.org/a");
}

#[test]
fn an_empty_unreadable_or_oversized_clipboard_changes_nothing() {
    let oversized = "a".repeat(40 * 1024);
    for clipboard in [
        HeldAnswers::default(),
        HeldAnswers::holding("\r\n"),
        HeldAnswers::holding(&oversized),
    ] {
        let mut session = Session::editing(clipboard);

        session.ctrl("v");
        session.answer();

        assert_eq!(session.text(), PAGE);
        assert!(session.app.ui.omnibox().is_all_selected());
    }
}

/// Something the user does between asking for a paste and its arrival.
type Meanwhile = fn(&mut Session);

#[test]
fn a_paste_is_dropped_once_the_user_touches_the_bar() {
    let touches: [(&str, Meanwhile); 6] = [
        ("typing", |session| session.character("z", Modifiers::NONE)),
        ("moving", |session| session.named(LogicalKey::ArrowLeft)),
        ("deleting", |session| session.named(LogicalKey::Backspace)),
        ("selecting", |session| session.ctrl("a")),
        ("focusing again", |session| session.ctrl("l")),
        ("leaving and returning", |session| {
            session.named(LogicalKey::Escape);
            session.ctrl("l");
        }),
    ];
    for (touch, act) in touches {
        let mut session = Session::editing(HeldAnswers::holding("pasted"));

        session.ctrl("v");
        act(&mut session);
        let left = session.text();
        session.answer();

        assert_eq!(session.text(), left, "{touch}");
    }
}

#[test]
fn a_paste_is_dropped_by_enter_and_by_a_navigation() {
    let mut session = Session::editing(HeldAnswers::holding("pasted"));
    session.ctrl("v");
    session.named(LogicalKey::Enter);
    session.answer();
    assert_eq!(session.text(), PAGE);

    session.ctrl("l");
    session.ctrl("v");
    session
        .app
        .navigate(network::Url::parse("http://example.net/").unwrap());
    session.answer();
    assert_eq!(session.text(), "http://example.net/");
}

#[test]
fn a_paste_is_dropped_by_going_back_to_a_kept_page() {
    let mut session = Session::over(HeldAnswers::holding("pasted"));
    load(&mut session.app, "<p>next</p>", "http://example.com/next");
    session.ctrl("l");
    session.ctrl("v");

    session
        .app
        .executor()
        .execute_ui(UiEffects::from(UiEffect::GoBack));
    session.answer();

    assert_eq!(session.text(), PAGE);
}

#[test]
fn a_page_that_only_finishes_loading_does_not_drop_the_paste() {
    let mut session = Session::editing(HeldAnswers::holding("pasted"));

    session.ctrl("v");
    load(&mut session.app, "<p>late</p>", "http://example.com/late");
    session.answer();

    assert_eq!(session.text(), "pasted");
}

#[test]
fn copy_takes_the_whole_selected_address_and_leaves_it() {
    for copy in ["c", "insert"] {
        let mut session = Session::editing(HeldAnswers::default());

        match copy {
            "insert" => session.press(LogicalKey::Insert, None, Modifiers::NONE.with_control()),
            letter => session.ctrl(letter),
        }

        assert_eq!(
            session.clipboard.contents().as_deref(),
            Some(PAGE),
            "{copy}"
        );
        assert_eq!(session.text(), PAGE);
    }
}

#[test]
fn cut_takes_the_address_and_removes_it() {
    let mut session = Session::editing(HeldAnswers::default());

    session.ctrl("x");
    assert_eq!(session.text(), PAGE, "nothing is removed before the answer");
    session.answer();

    assert_eq!(session.clipboard.contents().as_deref(), Some(PAGE));
    assert_eq!(session.text(), "");
}

#[test]
fn a_cut_the_clipboard_refuses_keeps_the_address_selected() {
    let mut session = Session::editing(HeldAnswers::occupied("kept"));

    session.ctrl("x");
    session.answer();

    assert_eq!(session.text(), PAGE);
    assert!(session.app.ui.omnibox().is_all_selected());
    assert_eq!(session.clipboard.contents().as_deref(), Some("kept"));
}

#[test]
fn a_cut_answered_after_the_user_moved_on_only_copies() {
    let touches: [fn(&mut Session); 4] = [
        |session| session.character("z", Modifiers::NONE),
        |session| session.named(LogicalKey::End),
        |session| session.named(LogicalKey::Escape),
        |session| session.ctrl("a"),
    ];
    for touch in touches {
        let mut session = Session::editing(HeldAnswers::default());

        session.ctrl("x");
        touch(&mut session);
        let left = session.text();
        session.answer();

        assert_eq!(session.text(), left);
        assert_eq!(session.clipboard.contents().as_deref(), Some(PAGE));
    }
}

#[test]
fn a_cut_answered_after_another_page_is_shown_keeps_its_address() {
    let next = "http://example.com/late";
    let mut session = Session::editing(HeldAnswers::default());

    session.ctrl("x");
    load(&mut session.app, "<p>late</p>", next);
    session.answer();

    assert_eq!(session.text(), next);
}

#[test]
fn a_paste_asked_after_a_cut_still_lands() {
    let mut session = Session::editing(HeldAnswers::holding("example.org"));

    session.ctrl("x");
    session.ctrl("v");
    session.answer();

    assert_eq!(session.text(), PAGE, "what was cut is what is pasted");
}

#[test]
fn copy_and_cut_without_a_selection_leave_the_clipboard_alone() {
    let mut session = Session::editing(HeldAnswers::holding("kept"));
    session.named(LogicalKey::End);

    session.ctrl("c");
    session.ctrl("x");

    assert_eq!(session.clipboard.contents().as_deref(), Some("kept"));
    assert_eq!(session.text(), PAGE);
}

#[test]
fn select_all_lets_a_paste_replace_what_was_typed() {
    let mut session = Session::editing(HeldAnswers::holding("new"));
    session.character("z", Modifiers::NONE);

    session.ctrl("a");
    session.ctrl("v");
    session.answer();

    assert_eq!(session.text(), "new");
}

#[test]
fn with_the_page_focused_the_four_keys_do_nothing() {
    let mut session = Session::over(HeldAnswers::holding("kept"));

    for letter in ["v", "c", "x", "a"] {
        session.ctrl(letter);
    }
    session.answer();

    assert!(session.clipboard.asked.borrow().is_empty());
    assert_eq!(session.clipboard.contents().as_deref(), Some("kept"));
    assert_eq!(session.text(), PAGE);
    assert!(!session.app.ui.omnibox().is_focused());
}

#[test]
fn without_a_clipboard_cut_keeps_the_address() {
    let attributes = initial_window_attributes().unwrap();
    let mut system = HeadlessWindowSystem::new();
    system.create_window(&attributes).unwrap();
    let mut presenter = RecordingPresenter::new();
    let mut app = super::test_support::loaded_app(attributes.initial_size());
    for letter in ["l", "x", "v"] {
        let logical = LogicalKey::Character(InputText::new(letter).unwrap());
        let event = KeyEvent::new(logical, KeyCode::UNIDENTIFIED, KeyState::Pressed)
            .with_modifiers(Modifiers::NONE.with_control());
        system.schedule(WindowEvent::Key(event));
    }

    pump(&mut system, &mut presenter, &mut app);

    assert_eq!(app.ui.omnibox().text(), PAGE);
}

#[test]
fn copy_cut_and_paste_act_on_the_selected_part() {
    let mut session = Session::editing(HeldAnswers::default());
    session.named(LogicalKey::End);
    for _ in 0..4 {
        session.shift(LogicalKey::ArrowLeft);
    }

    session.ctrl("c");
    assert_eq!(session.clipboard.contents().as_deref(), Some("com/"));
    session.ctrl("x");
    session.answer();
    assert_eq!(session.text(), "http://example.");
    session.ctrl("z");
    session.named(LogicalKey::End);
    session.ctrl("v");
    session.answer();
    assert_eq!(session.text(), "http://example.com/com/");
}

#[test]
fn copy_and_cut_leave_the_clipboard_alone_without_a_selection() {
    let mut session = Session::editing(HeldAnswers::holding("kept"));
    session.named(LogicalKey::End);

    session.ctrl("c");
    session.ctrl("x");
    session.answer();

    assert_eq!(session.clipboard.contents().as_deref(), Some("kept"));
}
