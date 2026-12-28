use network::Url;
use window::{InputText, LogicalKey};

use super::controller::OmniboxController;
use crate::domain::input::{BrowserCommand, UiEffect, UiInput};
use crate::domain::omnibox::{CursorPosition, EditKey, GapBuffer, OmniboxBuffer, OmniboxState};

#[test]
fn cursor_position_value_object() {
    let position = CursorPosition::new(42);
    assert_eq!(position.byte_offset(), 42);
    assert_eq!(format!("{position}"), "cursor@42");
    assert_eq!(CursorPosition::ZERO.byte_offset(), 0);
}

#[test]
fn empty_buffer_invariants() {
    let mut buffer = OmniboxBuffer::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(buffer.char_count(), 0);
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);
    assert_eq!(buffer.cursor_char_index(), 0);
    assert_eq!(buffer.text(), "");
    assert_eq!(buffer.text_before_cursor(), "");
    assert_eq!(buffer.text_after_cursor(), "");

    buffer.backspace();
    assert_eq!(buffer.len(), 0);

    buffer.delete();
    assert_eq!(buffer.len(), 0);

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);

    buffer.move_right();
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);
}

#[test]
fn ascii_editing_and_cursor_navigation() {
    let mut buffer = OmniboxBuffer::from_text("hello");
    assert_eq!(buffer.len(), 5);
    assert_eq!(buffer.char_count(), 5);
    assert_eq!(buffer.cursor_position(), CursorPosition::new(5));
    assert_eq!(buffer.text_before_cursor(), "hello");
    assert_eq!(buffer.text_after_cursor(), "");

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(4));
    assert_eq!(buffer.text_before_cursor(), "hell");
    assert_eq!(buffer.text_after_cursor(), "o");

    buffer.insert_text("X");
    assert_eq!(buffer.text(), "hellXo");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(5));

    buffer.backspace();
    assert_eq!(buffer.text(), "hello");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(4));

    buffer.delete();
    assert_eq!(buffer.text(), "hell");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(4));

    buffer.move_start();
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);
    assert_eq!(buffer.text_before_cursor(), "");
    assert_eq!(buffer.text_after_cursor(), "hell");

    buffer.delete();
    assert_eq!(buffer.text(), "ell");
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);

    buffer.move_end();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(3));

    buffer.set_text("world");
    assert_eq!(buffer.text(), "world");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(5));

    buffer.clear();
    assert!(buffer.is_empty());
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);
}

#[test]
fn multibyte_latin_accents_utf8() {
    let mut buffer = OmniboxBuffer::from_text("olá mundo");
    assert_eq!(buffer.char_count(), 9);
    assert_eq!(buffer.len(), 10);
    assert_eq!(buffer.cursor_position(), CursorPosition::new(10));

    buffer.move_start();
    buffer.move_right();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(1));
    buffer.move_right();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(2));

    buffer.move_right();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(4));
    assert_eq!(buffer.text_before_cursor(), "olá");
    assert_eq!(buffer.text_after_cursor(), " mundo");

    buffer.backspace();
    assert_eq!(buffer.text(), "ol mundo");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(2));

    buffer.insert_text("á");
    assert_eq!(buffer.text(), "olá mundo");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(4));

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(2));
    buffer.delete();
    assert_eq!(buffer.text(), "ol mundo");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(2));
}

#[test]
fn multibyte_cjk_characters_utf8() {
    let mut buffer = OmniboxBuffer::from_text("日本語");
    assert_eq!(buffer.char_count(), 3);
    assert_eq!(buffer.len(), 9);
    assert_eq!(buffer.cursor_position(), CursorPosition::new(9));

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(6));
    assert_eq!(buffer.text_before_cursor(), "日本");
    assert_eq!(buffer.text_after_cursor(), "語");

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(3));

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);

    buffer.delete();
    assert_eq!(buffer.text(), "本語");
    assert_eq!(buffer.len(), 6);
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);

    buffer.move_end();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(6));
    buffer.backspace();
    assert_eq!(buffer.text(), "本");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(3));
}

#[test]
fn multibyte_emoji_characters_utf8() {
    let mut buffer = OmniboxBuffer::from_text("🦀🚀");
    assert_eq!(buffer.char_count(), 2);
    assert_eq!(buffer.len(), 8);
    assert_eq!(buffer.cursor_position(), CursorPosition::new(8));

    buffer.move_left();
    assert_eq!(buffer.cursor_position(), CursorPosition::new(4));
    assert_eq!(buffer.text_before_cursor(), "🦀");
    assert_eq!(buffer.text_after_cursor(), "🚀");

    buffer.backspace();
    assert_eq!(buffer.text(), "🚀");
    assert_eq!(buffer.cursor_position(), CursorPosition::ZERO);

    buffer.insert_text("✨");
    assert_eq!(buffer.text(), "✨🚀");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(3));

    buffer.delete();
    assert_eq!(buffer.text(), "✨");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(3));
}

#[test]
fn newline_sanitization_in_insertion() {
    let mut buffer = OmniboxBuffer::new();
    buffer.insert_text("https://example.com\r\n/path\n");
    assert_eq!(buffer.text(), "https://example.com/path");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(24));
}

#[test]
fn single_line_sanitization_in_constructor_and_set_text() {
    let mut buffer = OmniboxBuffer::from_text("https://example.com\r\n/path\n");
    assert_eq!(buffer.text(), "https://example.com/path");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(24));

    buffer.set_text("first\r\nsecond\nthird");
    assert_eq!(buffer.text(), "firstsecondthird");
    assert_eq!(buffer.cursor_position(), CursorPosition::new(16));
}

#[test]
fn gap_buffer_capacity_expansion_and_slice_integrity() {
    let mut gap_buf = GapBuffer::new();
    assert!(gap_buf.is_empty());
    assert_eq!(gap_buf.len(), 0);

    // Insert text larger than DEFAULT_GAP_CAPACITY (64 bytes) to trigger growth
    let large_input = "a".repeat(100);
    gap_buf.insert_text(&large_input);
    assert_eq!(gap_buf.len(), 100);
    assert_eq!(gap_buf.char_count(), 100);
    assert_eq!(gap_buf.cursor_byte_offset(), 100);
    assert_eq!(gap_buf.text_before_cursor(), large_input);
    assert_eq!(gap_buf.text_after_cursor(), "");

    gap_buf.move_left();
    assert_eq!(gap_buf.cursor_byte_offset(), 99);
    assert_eq!(gap_buf.text_before_cursor(), "a".repeat(99));
    assert_eq!(gap_buf.text_after_cursor(), "a");
    assert_eq!(gap_buf.text(), large_input);

    gap_buf.insert_text("XYZ");
    assert_eq!(gap_buf.len(), 103);
    assert_eq!(gap_buf.cursor_byte_offset(), 102);
    assert_eq!(gap_buf.text_after_cursor(), "a");

    gap_buf.move_start();
    assert_eq!(gap_buf.cursor_byte_offset(), 0);
    assert_eq!(gap_buf.text_before_cursor(), "");
    assert_eq!(gap_buf.text_after_cursor().len(), 103);

    gap_buf.move_end();
    assert_eq!(gap_buf.cursor_byte_offset(), 103);
    assert_eq!(gap_buf.text_before_cursor().len(), 103);
    assert_eq!(gap_buf.text_after_cursor(), "");
}

#[test]
fn omnibox_state_lifecycle() {
    let mut state = OmniboxState::new();
    assert!(!state.is_focused());
    assert!(!state.is_all_selected());
    assert_eq!(state.active_url(), None);
    assert_eq!(state.text(), "");

    state.focus();
    assert!(state.is_focused());

    state.insert_text("rust");
    assert_eq!(state.text(), "rust");
    assert_eq!(state.cursor_position(), CursorPosition::new(4));

    state.select_all();
    assert!(state.is_all_selected());

    state.insert_text("a");
    assert_eq!(state.text(), "a");
    assert!(!state.is_all_selected());
    assert_eq!(state.cursor_position(), CursorPosition::new(1));

    state.select_all();
    state.backspace();
    assert_eq!(state.text(), "");
    assert!(!state.is_all_selected());

    state.insert_text("alloy");
    state.select_all();
    state.delete();
    assert_eq!(state.text(), "");
    assert!(!state.is_all_selected());

    state.insert_text("sample");
    state.select_all();
    state.move_left();
    assert!(!state.is_all_selected());
    assert_eq!(state.cursor_position(), CursorPosition::ZERO);

    state.select_all();
    state.move_right();
    assert!(!state.is_all_selected());
    assert_eq!(state.cursor_position(), CursorPosition::new(6));

    state.blur();
    assert!(!state.is_focused());
    assert!(!state.is_all_selected());
}

#[test]
fn omnibox_state_with_and_reset_to_url() {
    let url = Url::parse("https://example.com/").expect("valid url");
    let mut state = OmniboxState::with_url(url.clone());

    assert_eq!(state.active_url(), Some(&url));
    assert_eq!(state.text(), "https://example.com/");
    assert!(!state.is_focused());

    state.focus();
    state.select_all();
    state.insert_text("search query");
    assert_eq!(state.text(), "search query");
    assert!(state.is_focused());

    state.cancel_editing();
    assert_eq!(state.text(), "https://example.com/");
    assert!(!state.is_focused());

    let other_url = Url::parse("https://github.com/jaoppb/alloy").expect("valid url");
    state.focus();
    state.reset_to_url(&other_url);
    assert_eq!(state.active_url(), Some(&other_url));
    assert_eq!(state.text(), "https://github.com/jaoppb/alloy");
    assert!(!state.is_focused());
    assert!(!state.is_all_selected());
}

#[test]
fn controller_initialization_and_accessors() {
    let controller = OmniboxController::new();
    assert!(!controller.is_focused());
    assert!(!controller.is_all_selected());
    assert_eq!(controller.text(), "");
    assert_eq!(controller.state().active_url(), None);

    let url = Url::parse("https://example.com/page").expect("valid url");
    let mut controller = OmniboxController::with_url(url);
    assert!(!controller.is_focused());
    assert_eq!(controller.text(), "https://example.com/page");

    let new_url = Url::parse("https://example.org/").expect("valid url");
    controller.reset_to_url(&new_url);
    assert_eq!(controller.text(), "https://example.org/");
    assert_eq!(controller.state().active_url(), Some(&new_url));
}

#[test]
fn controller_focus_and_text_input_lifecycle() {
    let mut controller = OmniboxController::new();

    let effect = controller.handle_text_input("ignored");
    assert_eq!(effect, UiEffect::None);
    assert_eq!(controller.text(), "");

    let effect = controller.focus();
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert!(controller.is_focused());
    assert!(controller.is_all_selected());

    let effect = controller.handle_text_input("hello");
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert_eq!(controller.text(), "hello");
    assert!(!controller.is_all_selected());
}

#[test]
fn controller_escape_reverts_to_active_url() {
    let url = Url::parse("https://example.com/").expect("valid url");
    let mut controller = OmniboxController::with_url(url);

    let effect = controller.handle_escape();
    assert_eq!(effect, UiEffect::None);

    controller.focus();
    controller.handle_text_input("edits");
    assert_eq!(controller.text(), "edits");

    let effect = controller.handle_escape();
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert!(!controller.is_focused());
    assert_eq!(controller.text(), "https://example.com/");
}

#[test]
fn controller_enter_classifies_and_navigates() {
    let mut controller = OmniboxController::new();

    let effect = controller.handle_enter();
    assert_eq!(effect, UiEffect::None);

    controller.focus();
    controller.handle_text_input("rust-lang.org");

    let effect = controller.handle_enter();
    assert!(!controller.is_focused());
    let expected_url = Url::parse("https://rust-lang.org/").expect("valid url");
    assert_eq!(effect, UiEffect::Navigate(expected_url));
}

#[test]
fn controller_control_key_handling() {
    let mut controller = OmniboxController::new();

    let effect = controller.handle_edit_key(EditKey::Backspace);
    assert_eq!(effect, UiEffect::None);

    controller.focus();
    controller.handle_text_input("cat");
    assert_eq!(controller.text(), "cat");

    let effect = controller.handle_edit_key(EditKey::Backspace);
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert_eq!(controller.text(), "ca");

    let effect = controller.handle_edit_key(EditKey::ArrowLeft);
    assert_eq!(effect, UiEffect::ChromeDamaged);

    controller.handle_text_input("o");
    assert_eq!(controller.text(), "coa");

    let effect = controller.handle_edit_key(EditKey::Home);
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert_eq!(controller.state().cursor_position(), CursorPosition::ZERO);

    let effect = controller.handle_edit_key(EditKey::End);
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert_eq!(controller.state().cursor_position(), CursorPosition::new(3));

    let effect = controller.handle_edit_key(EditKey::Delete);
    assert_eq!(effect, UiEffect::ChromeDamaged);
}

#[test]
fn controller_handle_input_routes_all_variants() {
    let mut controller = OmniboxController::new();

    let effect = controller.handle_input(&UiInput::Command(BrowserCommand::FocusOmnibox));
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert!(controller.is_focused());

    let effect = controller.handle_input(&UiInput::Insert(InputText::new("query").unwrap()));
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert_eq!(controller.text(), "query");

    let effect = controller.handle_input(&UiInput::Edit(EditKey::Backspace));
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert_eq!(controller.text(), "quer");

    let effect = controller.handle_input(&UiInput::Edit(EditKey::Escape));
    assert_eq!(effect, UiEffect::ChromeDamaged);
    assert!(!controller.is_focused());

    controller.handle_input(&UiInput::Command(BrowserCommand::FocusOmnibox));
    let effect = controller.handle_input(&UiInput::Edit(EditKey::Enter));
    let expected_url =
        Url::parse("https://duckduckgo.com/?q=quer").expect("valid search destination url");
    assert_eq!(effect, UiEffect::Navigate(expected_url));
}

#[test]
fn only_editing_submit_and_cancel_keys_become_edit_keys() {
    assert_eq!(
        EditKey::from_logical(&LogicalKey::Backspace),
        Some(EditKey::Backspace)
    );
    assert_eq!(
        EditKey::from_logical(&LogicalKey::Enter),
        Some(EditKey::Enter)
    );
    assert_eq!(EditKey::from_logical(&LogicalKey::Tab), None);
    assert_eq!(EditKey::from_logical(&LogicalKey::PageUp), None);
    assert_eq!(EditKey::from_logical(&LogicalKey::Shift), None);
}

/// A focused controller on a loaded page, after Enter on `typed` was rejected.
fn rejected(typed: &str) -> OmniboxController {
    let url = Url::parse("https://example.com/").expect("valid url");
    let mut controller = OmniboxController::with_url(url);
    controller.focus();
    controller.handle_text_input(typed);
    assert!(matches!(
        controller.handle_enter(),
        UiEffect::SubmitRejected(_)
    ));
    controller
}

#[test]
fn a_rejected_submit_keeps_focus_and_text_and_reports_the_cause_only() {
    for typed in [
        "https://alice:hunter2@example.com",
        "ftp://example.org/file",
        "javascript://alert(1)",
    ] {
        let mut controller = rejected(typed);
        assert!(controller.is_focused());
        assert!(controller.state().is_invalid());
        assert_eq!(controller.text(), typed);
        assert_eq!(
            controller.state().cursor_position(),
            CursorPosition::new(typed.len())
        );

        let UiEffect::SubmitRejected(error) = controller.handle_enter() else {
            panic!("a second Enter is rejected again");
        };
        let report = format!("{error} {error:?}");
        for typed_part in ["alice", "hunter2", "example"] {
            assert!(!report.contains(typed_part), "the error repeats typed text");
        }
    }
}

#[test]
fn the_rejected_mark_lasts_until_the_text_changes() {
    let mut controller = rejected("ftp://example.org");
    for key in [
        EditKey::Delete,
        EditKey::ArrowLeft,
        EditKey::Home,
        EditKey::ArrowRight,
        EditKey::End,
    ] {
        controller.handle_edit_key(key);
        assert!(controller.state().is_invalid(), "{key:?} changes no text");
    }
    controller.focus();
    assert!(controller.state().is_invalid());

    controller.handle_edit_key(EditKey::End);
    controller.handle_edit_key(EditKey::Backspace);
    assert!(!controller.state().is_invalid());

    let mut controller = rejected("ftp://example.org");
    controller.handle_edit_key(EditKey::Home);
    controller.handle_edit_key(EditKey::Delete);
    assert!(!controller.state().is_invalid());

    let mut controller = rejected("ftp://example.org");
    controller.handle_text_input("x");
    assert!(!controller.state().is_invalid());
}

#[test]
fn ending_the_edit_drops_the_rejected_mark_and_shows_the_page_url() {
    let mut controller = rejected("ftp://example.org");
    controller.handle_escape();
    assert!(!controller.state().is_invalid());
    assert_eq!(controller.text(), "https://example.com/");

    let mut controller = rejected("ftp://example.org");
    let next = Url::parse("https://example.net/").expect("valid url");
    controller.reset_to_url(&next);
    assert!(!controller.state().is_invalid());
    assert!(!controller.is_focused());
}

fn url(text: &str) -> Url {
    Url::parse(text).expect("valid url")
}

#[test]
fn a_late_load_leaves_an_edited_focused_address_alone() {
    let mut state = OmniboxState::with_url(url("http://example.com/old"));
    state.focus();
    state.insert_text("x");
    state.mark_invalid();
    let typed = state.text().into_owned();
    let cursor = state.cursor_position();

    state.show_loaded_url(&url("http://example.com/new"));

    assert_eq!(state.text(), typed);
    assert_eq!(state.cursor_position(), cursor);
    assert!(state.is_focused() && state.is_invalid());
    state.cancel_editing();
    assert_eq!(state.text(), "http://example.com/new");
}

#[test]
fn a_late_load_keeps_an_address_the_user_emptied() {
    let mut state = OmniboxState::with_url(url("http://example.com/old"));
    state.focus();
    state.select_all();
    state.delete();

    state.show_loaded_url(&url("http://example.com/new"));

    assert_eq!(state.text(), "");
}

#[test]
fn a_late_load_updates_an_untouched_focused_address_and_keeps_it_selected() {
    let mut state = OmniboxState::with_url(url("http://example.com/old"));
    state.focus();

    state.show_loaded_url(&url("http://example.com/new"));

    assert_eq!(state.text(), "http://example.com/new");
    assert!(state.is_focused() && state.is_all_selected());
}

#[test]
fn a_load_resets_an_unfocused_address() {
    let mut state = OmniboxState::with_url(url("http://example.com/old"));

    state.show_loaded_url(&url("http://example.com/new"));

    assert_eq!(state.text(), "http://example.com/new");
    assert!(!state.is_focused() && !state.is_all_selected());
}

#[test]
fn a_selection_kept_from_a_longer_text_stays_inside_the_new_one() {
    let mut state = OmniboxState::new();
    state.focus();
    state.insert_text("é");

    state.select(40, 1);

    assert_eq!(state.selection(), Some(0..2));
    state.backspace();
    assert_eq!(state.text(), "");
}
