#![allow(clippy::unwrap_used)]

use graphics::{Au, Point, Rect, Size};
use platform::HostOs;
use region::{ContentRegion, ContextId, LayoutEpoch, RegionId};
use window::{
    FunctionKey, InputText, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers, PhysicalPosition,
    PointerButton, ScrollDelta, ScrollMovement, SurfaceSize,
};

use super::{InputRouter, UiController};
use crate::application::omnibox::BarLayout;
use crate::domain::input::{
    BrowserCommand, FocusTarget, Keymap, KeymapBinding, UiEffect, UiEffects, UiInput,
};
use crate::domain::omnibox::{EditKey, Motion};
use crate::domain::render_tree::UiRenderTree;
use crate::domain::theme::OmniboxTheme;

const CTRL: Modifiers = Modifiers::NONE.with_control();
const ALT: Modifiers = Modifiers::NONE.with_alt();
const ALT_GRAPH: Modifiers = Modifiers::NONE.with_alt_graph();
const CTRL_ALT: Modifiers = Modifiers::NONE.with_control().with_alt();

fn text(value: &str) -> InputText {
    InputText::new(value).unwrap()
}

fn key(
    logical: LogicalKey,
    physical: KeyCode,
    typed: Option<&str>,
    modifiers: Modifiers,
    state: KeyState,
) -> KeyEvent {
    let event = KeyEvent::new(logical, physical, state).with_modifiers(modifiers);
    match typed {
        Some(typed) => event.with_text(text(typed)),
        None => event,
    }
}

/// A character key pressed the way `winit` reports it: logical and text agree.
fn typed(value: &str, physical: KeyCode, modifiers: Modifiers) -> KeyEvent {
    let logical = LogicalKey::Character(text(value));
    key(logical, physical, Some(value), modifiers, KeyState::Pressed)
}

fn router(host: HostOs) -> InputRouter {
    InputRouter::new(Keymap::for_host(HostOs::Other), host)
}

fn route(event: &KeyEvent) -> Option<UiInput> {
    router(HostOs::Other).route_key(event, FocusTarget::Content)
}

#[allow(clippy::unnecessary_wraps, reason = "compared with route_key's Option")]
fn insert(value: &str) -> Option<UiInput> {
    Some(UiInput::Insert(text(value)))
}

#[allow(clippy::unnecessary_wraps, reason = "compared with route_key's Option")]
fn focus_command() -> Option<UiInput> {
    Some(UiInput::Command(BrowserCommand::FocusOmnibox))
}

#[test]
fn ctrl_l_and_alt_d_resolve_to_the_focus_command_even_though_winit_reports_text() {
    assert_eq!(route(&typed("l", KeyCode::KEY_L, CTRL)), focus_command());
    assert_eq!(route(&typed("d", KeyCode::KEY_D, ALT)), focus_command());
    let super_l = typed("l", KeyCode::KEY_L, Modifiers::NONE.with_super_key());
    assert_eq!(route(&super_l), focus_command());
}

#[test]
fn alt_gr_q_types_an_at_sign() {
    assert_eq!(route(&typed("@", KeyCode::KEY_Q, ALT_GRAPH)), insert("@"));
}

#[test]
fn ctrl_alt_gr_l_stays_bindable() {
    let chord = Modifiers::NONE.with_control().with_alt_graph();
    let (keymap, _) = Keymap::from_bindings(
        HostOs::Other,
        [KeymapBinding::new("ctrl+altgr+l", "focus_omnibox")],
    );
    let router = InputRouter::new(keymap, HostOs::Other);
    let event = typed("l", KeyCode::KEY_L, chord);
    assert_eq!(
        router.route_key(&event, FocusTarget::Content),
        focus_command()
    );
}

#[test]
fn windows_ctrl_alt_types_text_even_with_a_ctrl_alt_binding() {
    let (keymap, _) = Keymap::from_bindings(
        HostOs::Other,
        [KeymapBinding::new("ctrl+alt+q", "focus_omnibox")],
    );
    let windows = InputRouter::new(keymap, HostOs::Windows);
    let at_sign = typed("@", KeyCode::KEY_Q, CTRL_ALT);
    assert_eq!(
        windows.route_key(&at_sign, FocusTarget::Content),
        insert("@")
    );
}

#[test]
fn ctrl_alt_text_is_dropped_off_windows() {
    assert_eq!(route(&typed("@", KeyCode::KEY_Q, CTRL_ALT)), None);
    let shifted = CTRL_ALT.with_shift();
    let windows = router(HostOs::Windows);
    assert_eq!(
        windows.route_key(&typed("@", KeyCode::KEY_Q, shifted), FocusTarget::Content),
        insert("@"),
        "Shift never blocks",
    );
}

#[test]
fn windows_ctrl_alt_with_super_is_not_alt_gr() {
    let event = typed("@", KeyCode::KEY_Q, CTRL_ALT.with_super_key());
    assert_eq!(
        router(HostOs::Windows).route_key(&event, FocusTarget::Content),
        None
    );
}

#[test]
fn an_unbound_ctrl_k_inserts_nothing() {
    assert_eq!(route(&typed("k", KeyCode::KEY_K, CTRL)), None);
    let super_k = typed("k", KeyCode::KEY_K, Modifiers::NONE.with_super_key());
    assert_eq!(route(&super_k), None);
    assert_eq!(route(&typed("k", KeyCode::KEY_K, ALT)), None);
}

#[test]
fn shift_never_blocks_typing() {
    let shifted = typed("A", KeyCode::KEY_A, Modifiers::NONE.with_shift());
    assert_eq!(route(&shifted), insert("A"));
}

#[test]
fn macos_option_composes_text_while_cmd_is_a_command() {
    let mac = router(HostOs::MacOs);
    let option_e = typed("é", KeyCode::KEY_E, ALT);
    assert_eq!(mac.route_key(&option_e, FocusTarget::Content), insert("é"));
    let cmd_l = typed("l", KeyCode::KEY_L, Modifiers::NONE.with_super_key());
    assert_eq!(mac.route_key(&cmd_l, FocusTarget::Content), focus_command());
    let cmd_k = typed("k", KeyCode::KEY_K, Modifiers::NONE.with_super_key());
    assert_eq!(mac.route_key(&cmd_k, FocusTarget::Content), None);
}

#[test]
fn macos_option_backspace_deletes_a_word() {
    let backspace = key(
        LogicalKey::Backspace,
        KeyCode::BACKSPACE,
        None,
        ALT,
        KeyState::Pressed,
    );
    assert_eq!(
        router(HostOs::MacOs).route_key(&backspace, FocusTarget::Omnibox),
        Some(UiInput::Edit(EditKey::DeleteTo(Motion::WordLeft)))
    );
}

#[test]
fn a_release_never_produces_input() {
    let release = |event: KeyEvent| {
        key(
            event.logical().clone(),
            event.physical(),
            event.text().map(InputText::as_str),
            event.modifiers(),
            KeyState::Released,
        )
    };
    assert_eq!(route(&release(typed("l", KeyCode::KEY_L, CTRL))), None);
    assert_eq!(
        route(&release(typed("a", KeyCode::KEY_A, Modifiers::NONE))),
        None
    );
    let backspace = key(
        LogicalKey::Backspace,
        KeyCode::BACKSPACE,
        None,
        Modifiers::NONE,
        KeyState::Released,
    );
    assert_eq!(route(&backspace), None);
}

#[test]
fn a_held_focus_chord_fires_once_but_a_held_edit_key_repeats() {
    let repeat = |logical, physical, typed, modifiers| {
        key(logical, physical, typed, modifiers, KeyState::Repeated)
    };
    let ctrl_l = repeat(
        LogicalKey::Character(text("l")),
        KeyCode::KEY_L,
        Some("l"),
        CTRL,
    );
    assert_eq!(route(&ctrl_l), None);
    let backspace = repeat(
        LogicalKey::Backspace,
        KeyCode::BACKSPACE,
        None,
        Modifiers::NONE,
    );
    assert_eq!(route(&backspace), Some(UiInput::Edit(EditKey::Backspace)));
    let letter = repeat(
        LogicalKey::Character(text("a")),
        KeyCode::KEY_A,
        Some("a"),
        Modifiers::NONE,
    );
    assert_eq!(route(&letter), insert("a"));
}

#[test]
fn a_held_enter_submits_on_the_press_only() {
    let enter = |state| {
        key(
            LogicalKey::Enter,
            KeyCode::ENTER,
            None,
            Modifiers::NONE,
            state,
        )
    };

    assert_eq!(
        route(&enter(KeyState::Pressed)),
        Some(UiInput::Edit(EditKey::Enter))
    );
    assert_eq!(route(&enter(KeyState::Repeated)), None);
}

#[test]
fn named_editing_keys_edit_unless_a_command_modifier_is_held() {
    let backspace = |modifiers| {
        key(
            LogicalKey::Backspace,
            KeyCode::BACKSPACE,
            None,
            modifiers,
            KeyState::Pressed,
        )
    };
    assert_eq!(
        route(&backspace(Modifiers::NONE)),
        Some(UiInput::Edit(EditKey::Backspace))
    );
    assert_eq!(
        route(&backspace(Modifiers::NONE.with_shift())),
        Some(UiInput::Edit(EditKey::Backspace))
    );
    assert_eq!(
        route(&backspace(CTRL)),
        Some(UiInput::Edit(EditKey::DeleteTo(Motion::WordLeft)))
    );
    assert_eq!(route(&backspace(ALT)), None);
    assert_eq!(
        route(&backspace(ALT_GRAPH)),
        Some(UiInput::Edit(EditKey::Backspace))
    );
}

#[test]
fn input_method_commits_route_to_an_insert() {
    assert_eq!(
        InputRouter::route_text(text("é")),
        UiInput::Insert(text("é"))
    );
}

#[test]
fn the_controller_focuses_types_and_ignores_unfocused_typing() {
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    assert_eq!(controller.focus(), FocusTarget::Content);
    assert_eq!(
        controller.handle_key(&window_tree(), &typed("a", KeyCode::KEY_A, Modifiers::NONE)),
        UiEffects::none()
    );
    assert_eq!(
        controller.handle_key(&window_tree(), &typed("l", KeyCode::KEY_L, CTRL)),
        UiEffects::from(UiEffect::ChromeDamaged)
    );
    assert_eq!(controller.focus(), FocusTarget::Omnibox);
    assert_eq!(
        controller.handle_key(&window_tree(), &typed("x", KeyCode::KEY_X, CTRL)),
        UiEffects::none()
    );
    controller.handle_key(&window_tree(), &typed("q", KeyCode::KEY_Q, Modifiers::NONE));
    assert_eq!(controller.omnibox().text(), "q");
    controller.handle_text_committed(text("é"));
    assert_eq!(controller.omnibox().text(), "qé");
}

// ---- pointer ----

fn link_region() -> ContentRegion {
    let au = |pixels| Au::from_whole_px(pixels).unwrap();
    let bounds = Rect::new(
        Point::new(au(10), au(10)),
        Size::new(au(20), au(20)).unwrap(),
    );
    let id = RegionId::new(ContextId::ROOT, LayoutEpoch::INITIAL.next(), 0);
    ContentRegion::new(id, bounds)
}

fn tree_with(region: ContentRegion) -> UiRenderTree {
    let size = SurfaceSize::new(800, 600).unwrap();
    UiRenderTree::build(size, &OmniboxTheme::DEFAULT, [region]).unwrap()
}

fn chrome_position() -> PhysicalPosition {
    PhysicalPosition::new(200.0, 20.0)
}

fn content_position(document_y: f64) -> PhysicalPosition {
    let chrome = f64::from(OmniboxTheme::DEFAULT.chrome_height().to_px().get());
    PhysicalPosition::new(20.0, chrome + document_y)
}

#[test]
fn clicking_the_chrome_focuses_the_omnibox() {
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    let tree = tree_with(link_region());
    assert_eq!(
        press(&mut controller, &tree, chrome_position()),
        UiEffects::from(UiEffect::ChromeDamaged)
    );
    assert_eq!(controller.focus(), FocusTarget::Omnibox);
}

#[test]
fn clicking_a_link_asks_the_browser_to_follow_it_and_takes_focus_from_the_omnibox() {
    let region = link_region();
    let tree = tree_with(region);
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    press(&mut controller, &tree, chrome_position());
    let effect = press(&mut controller, &tree, content_position(20.0));
    let expected = UiEffects::from(UiEffect::ChromeDamaged).then(UiEffect::FollowLink(region.id()));
    assert_eq!(
        effect, expected,
        "ending address editing damages the chrome too"
    );
    assert_eq!(controller.focus(), FocusTarget::Content);
}

#[test]
fn clicking_a_link_without_address_editing_only_follows_it() {
    let region = link_region();
    let tree = tree_with(region);
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    let effect = press(&mut controller, &tree, content_position(20.0));
    assert_eq!(effect, UiEffects::from(UiEffect::FollowLink(region.id())));
}

#[test]
fn clicking_empty_page_content_only_moves_focus() {
    let tree = tree_with(link_region());
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    assert_eq!(
        press(&mut controller, &tree, content_position(300.0)),
        UiEffects::none()
    );
    press(&mut controller, &tree, chrome_position());
    let effect = press(&mut controller, &tree, content_position(300.0));
    assert_eq!(effect, UiEffects::from(UiEffect::ChromeDamaged));
    assert_eq!(controller.focus(), FocusTarget::Content);
}

#[test]
fn enter_in_the_omnibox_navigates_and_returns_focus_to_the_page() {
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    controller.handle_key(&window_tree(), &typed("l", KeyCode::KEY_L, CTRL));
    controller.handle_text_committed(text("example.com"));
    let enter = key(
        LogicalKey::Enter,
        KeyCode::ENTER,
        None,
        Modifiers::NONE,
        KeyState::Pressed,
    );
    let effects: Vec<UiEffect> = controller
        .handle_key(&window_tree(), &enter)
        .into_iter()
        .collect();
    assert!(matches!(effects.as_slice(), [UiEffect::Navigate(_)]));
    assert_eq!(controller.focus(), FocusTarget::Content);
}

fn window_tree() -> UiRenderTree {
    let viewport = SurfaceSize::new(800, 600).unwrap();
    UiRenderTree::build(viewport, &OmniboxTheme::DEFAULT, []).unwrap()
}

// ---- scrolling (#371) ----

fn named(logical: LogicalKey, modifiers: Modifiers, state: KeyState) -> KeyEvent {
    let typed = matches!(logical, LogicalKey::Space).then_some(" ");
    key(logical, KeyCode::KEY_A, typed, modifiers, state)
}

fn px(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

fn scroll_by(x: i32, y: i32) -> UiEffect {
    UiEffect::ScrollBy { x: px(x), y: px(y) }
}

fn effects_of(effects: UiEffects) -> Vec<UiEffect> {
    effects.into_iter().collect()
}

#[test]
fn each_default_key_scrolls_the_focused_page_and_repeats_while_held() {
    let tree = window_tree();
    let rows = i32::try_from(tree.content_size().unwrap().unwrap().height()).unwrap();
    let page = rows - 40;
    let shift = Modifiers::NONE.with_shift();
    let expected = [
        (LogicalKey::ArrowUp, Modifiers::NONE, scroll_by(0, -40)),
        (LogicalKey::ArrowDown, Modifiers::NONE, scroll_by(0, 40)),
        (LogicalKey::ArrowLeft, Modifiers::NONE, scroll_by(-40, 0)),
        (LogicalKey::ArrowRight, Modifiers::NONE, scroll_by(40, 0)),
        (LogicalKey::PageUp, Modifiers::NONE, scroll_by(0, -page)),
        (LogicalKey::PageDown, Modifiers::NONE, scroll_by(0, page)),
        (LogicalKey::Space, shift, scroll_by(0, -page)),
        (LogicalKey::Space, Modifiers::NONE, scroll_by(0, page)),
        (LogicalKey::Home, Modifiers::NONE, UiEffect::ScrollToTop),
        (LogicalKey::End, Modifiers::NONE, UiEffect::ScrollToBottom),
    ];
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);

    for (logical, modifiers, effect) in expected {
        for state in [KeyState::Pressed, KeyState::Repeated] {
            let event = named(logical.clone(), modifiers, state);
            let asked = effects_of(controller.handle_key(&tree, &event));
            assert_eq!(
                asked.as_slice(),
                std::slice::from_ref(&effect),
                "{logical:?} {state:?}"
            );
        }
    }
}

#[test]
fn a_page_step_never_moves_less_than_the_overlap() {
    let viewport = SurfaceSize::new(800, 40).unwrap();
    let tree = UiRenderTree::build(viewport, &OmniboxTheme::DEFAULT, [])
        .unwrap_or_else(|_| UiRenderTree::fallback(viewport, &OmniboxTheme::DEFAULT));
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    let event = named(LogicalKey::PageDown, Modifiers::NONE, KeyState::Pressed);

    assert_eq!(
        effects_of(controller.handle_key(&tree, &event)),
        [scroll_by(0, 40)]
    );
}

#[test]
fn with_the_address_bar_focused_the_same_keys_edit_and_type() {
    let tree = window_tree();
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    controller.handle_key(&tree, &typed("l", KeyCode::KEY_L, CTRL));

    for logical in [LogicalKey::Home, LogicalKey::Space, LogicalKey::ArrowLeft] {
        let event = named(logical.clone(), Modifiers::NONE, KeyState::Pressed);
        let asked = effects_of(controller.handle_key(&tree, &event));
        assert_eq!(asked, [UiEffect::ChromeDamaged], "{logical:?}");
    }
    assert_eq!(controller.omnibox().text(), " ");
}

#[test]
fn a_script_can_bind_a_scroll_command_to_another_key() {
    let (keymap, rejected) =
        Keymap::from_bindings(HostOs::Other, [KeymapBinding::new("j", "scroll_down")]);
    assert!(rejected.is_empty());
    let mut controller = UiController::new(keymap, HostOs::Other);
    let event = typed("j", KeyCode::KEY_J, Modifiers::NONE);

    assert_eq!(
        effects_of(controller.handle_key(&window_tree(), &event)),
        [scroll_by(0, 40)]
    );
}

fn wheel(delta: ScrollDelta, modifiers: Modifiers, pointer: Option<f64>) -> Vec<UiEffect> {
    let controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    let pointer = pointer.map(|y| PhysicalPosition::new(100.0, y));
    effects_of(controller.handle_scroll(&window_tree(), delta, modifiers, pointer))
}

fn lines(x: f64, y: f64) -> ScrollDelta {
    ScrollDelta::Lines(ScrollMovement::new(x, y).unwrap())
}

#[test]
fn a_line_is_a_hundred_pixels_and_pixels_are_themselves() {
    let pixels = ScrollDelta::Pixels(ScrollMovement::new(3.0, -7.0).unwrap());

    assert_eq!(
        wheel(lines(0.0, 1.0), Modifiers::NONE, None),
        [scroll_by(0, 100)]
    );
    assert_eq!(
        wheel(lines(-0.25, 0.0), Modifiers::NONE, None),
        [scroll_by(-25, 0)]
    );
    assert_eq!(
        wheel(pixels, Modifiers::NONE, Some(300.0)),
        [scroll_by(3, -7)]
    );
}

#[test]
fn shift_turns_the_wheel_sideways_and_ctrl_or_super_stops_it() {
    let shift = Modifiers::NONE.with_shift();
    let super_key = Modifiers::NONE.with_super_key();

    assert_eq!(wheel(lines(0.0, 1.0), shift, None), [scroll_by(100, 0)]);
    assert_eq!(wheel(lines(1.0, 2.0), shift, None), [scroll_by(100, 200)]);
    assert!(wheel(lines(0.0, 1.0), CTRL, None).is_empty());
    assert!(wheel(lines(0.0, 1.0), super_key, None).is_empty());
}

#[test]
fn the_wheel_does_nothing_over_the_chrome() {
    assert!(wheel(lines(0.0, 1.0), Modifiers::NONE, Some(10.0)).is_empty());
}

#[test]
fn history_keys_and_buttons_work_with_the_address_bar_focused() {
    let tree = window_tree();
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    controller.handle_key(&tree, &typed("l", KeyCode::KEY_L, CTRL));

    let alt_left = named(LogicalKey::ArrowLeft, ALT, KeyState::Pressed);
    assert_eq!(
        effects_of(controller.handle_key(&tree, &alt_left)),
        [UiEffect::GoBack]
    );
    let forward = controller.handle_button(&tree, PointerButton::Forward, Modifiers::NONE);
    assert_eq!(effects_of(forward), [UiEffect::GoForward]);
}

#[test]
fn a_held_history_key_goes_one_step() {
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    let held = named(LogicalKey::ArrowLeft, ALT, KeyState::Repeated);

    assert!(effects_of(controller.handle_key(&window_tree(), &held)).is_empty());
}

#[test]
fn a_scroll_command_on_a_button_needs_page_focus() {
    let (keymap, _) = Keymap::from_bindings(
        HostOs::Other,
        [KeymapBinding::new("mouse:middle", "scroll_down")],
    );
    let tree = window_tree();
    let mut controller = UiController::new(keymap, HostOs::Other);
    let pressed = controller.handle_button(&tree, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(effects_of(pressed), [scroll_by(0, 40)]);

    press(&mut controller, &tree, PhysicalPosition::new(100.0, 10.0));
    let pressed = controller.handle_button(&tree, PointerButton::Middle, Modifiers::NONE);
    assert!(effects_of(pressed).is_empty());
}

#[test]
fn reload_works_with_the_address_bar_focused_and_a_held_key_reloads_once() {
    let tree = window_tree();
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    controller.handle_key(&tree, &typed("l", KeyCode::KEY_L, CTRL));

    let pressed = typed("r", KeyCode::KEY_R, CTRL);
    assert_eq!(
        effects_of(controller.handle_key(&tree, &pressed)),
        [UiEffect::Reload]
    );
    let f5 = LogicalKey::Function(FunctionKey::new(5).unwrap());
    let held = named(f5, Modifiers::NONE, KeyState::Repeated);
    assert!(effects_of(controller.handle_key(&tree, &held)).is_empty());
}

#[test]
fn escape_stops_from_the_page_and_cancels_editing_in_the_address_bar() {
    let tree = window_tree();
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    let escape = named(LogicalKey::Escape, Modifiers::NONE, KeyState::Pressed);

    assert_eq!(
        effects_of(controller.handle_key(&tree, &escape)),
        [UiEffect::Stop]
    );
    controller.handle_key(&tree, &typed("l", KeyCode::KEY_L, CTRL));
    assert_eq!(
        effects_of(controller.handle_key(&tree, &escape)),
        [UiEffect::ChromeDamaged]
    );
    assert_eq!(controller.focus(), FocusTarget::Content);
}

#[test]
fn a_held_clipboard_chord_fires_once() {
    let router = router(HostOs::Other);
    for letter in ["v", "c", "x", "a"] {
        let event = key(
            LogicalKey::Character(text(letter)),
            KeyCode::UNIDENTIFIED,
            Some(letter),
            CTRL,
            KeyState::Repeated,
        );

        assert_eq!(
            router.route_key(&event, FocusTarget::Omnibox),
            None,
            "{letter}"
        );
    }
}

/// A press with no modifiers, at time zero, over the block test font.
fn press(
    controller: &mut UiController,
    tree: &UiRenderTree,
    position: PhysicalPosition,
) -> UiEffects {
    let font = graphics::SyntheticFontProvider::new();
    let width = graphics::Au::from_whole_px(800).unwrap();
    let layout = BarLayout::new(&OmniboxTheme::DEFAULT, width, &font);
    controller.handle_press(
        tree,
        position,
        Modifiers::NONE,
        core::time::Duration::ZERO,
        &layout,
    )
}

fn edit_of(host: HostOs, logical: LogicalKey, modifiers: Modifiers) -> Option<UiInput> {
    let event = named(logical, modifiers, KeyState::Pressed);
    InputRouter::new(Keymap::for_host(host), host).route_key(&event, FocusTarget::Omnibox)
}

#[test]
fn each_host_moves_and_deletes_by_word_with_its_own_key() {
    let option = ALT;
    let command = Modifiers::NONE.with_super_key();
    let cases = [
        (
            HostOs::Other,
            LogicalKey::ArrowRight,
            CTRL,
            EditKey::Move(Motion::WordEnd),
        ),
        (
            HostOs::Windows,
            LogicalKey::ArrowRight,
            CTRL,
            EditKey::Move(Motion::NextWord),
        ),
        (
            HostOs::MacOs,
            LogicalKey::ArrowRight,
            option,
            EditKey::Move(Motion::WordEnd),
        ),
        (
            HostOs::MacOs,
            LogicalKey::ArrowLeft,
            command,
            EditKey::Move(Motion::Start),
        ),
        (
            HostOs::MacOs,
            LogicalKey::ArrowRight,
            command.with_shift(),
            EditKey::Select(Motion::End),
        ),
        (
            HostOs::MacOs,
            LogicalKey::Backspace,
            option,
            EditKey::DeleteTo(Motion::WordLeft),
        ),
        (
            HostOs::Windows,
            LogicalKey::Delete,
            CTRL,
            EditKey::DeleteTo(Motion::NextWord),
        ),
    ];

    for (host, logical, modifiers, edit) in cases {
        assert_eq!(
            edit_of(host, logical.clone(), modifiers),
            Some(UiInput::Edit(edit)),
            "{host:?} {logical:?}"
        );
    }
}

#[test]
fn a_modifier_that_is_no_text_key_leaves_the_caret_alone() {
    let alt_gr_arrow = CTRL.with_alt_graph();

    assert_eq!(edit_of(HostOs::MacOs, LogicalKey::ArrowRight, CTRL), None);
    assert_eq!(
        edit_of(HostOs::Other, LogicalKey::Home, ALT),
        None,
        "Alt+Home is a browser's, not the field's"
    );
    assert_eq!(
        edit_of(HostOs::Other, LogicalKey::ArrowRight, alt_gr_arrow),
        Some(UiInput::Edit(EditKey::ArrowRight))
    );
}
