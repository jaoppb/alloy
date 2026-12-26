#![allow(clippy::unwrap_used)]

use platform::HostOs;
use window::{
    FunctionKey, InputText, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers, PointerButton,
};

use super::{ActionName, BrowserCommand, ChordKey, KeyChord, Keymap, KeymapBinding, KeymapError};

fn character(value: &str) -> LogicalKey {
    LogicalKey::Character(InputText::new(value).unwrap())
}

fn letter(modifiers: Modifiers, value: &str) -> KeyChord {
    KeyChord::new(modifiers, ChordKey::Logical(character(value)))
}

fn press(logical: LogicalKey, physical: KeyCode, modifiers: Modifiers) -> KeyEvent {
    KeyEvent::new(logical, physical, KeyState::Pressed).with_modifiers(modifiers)
}

#[test]
fn default_keymap_binds_the_focus_shortcuts() {
    let keymap = Keymap::for_host(HostOs::Other);
    let ctrl = Modifiers::NONE.with_control();
    let super_key = Modifiers::NONE.with_super_key();
    let alt = Modifiers::NONE.with_alt();
    for event in [
        press(character("l"), KeyCode::KEY_L, ctrl),
        press(character("l"), KeyCode::KEY_L, super_key),
        press(character("d"), KeyCode::KEY_D, alt),
    ] {
        assert_eq!(keymap.resolve(&event), Some(BrowserCommand::FocusOmnibox));
    }
}

#[test]
fn chords_match_the_physical_key_when_the_logical_key_is_not_latin() {
    let russian_ctrl_l = press(
        character("д"),
        KeyCode::KEY_L,
        Modifiers::NONE.with_control(),
    );
    assert_eq!(
        Keymap::for_host(HostOs::Other).resolve(&russian_ctrl_l),
        Some(BrowserCommand::FocusOmnibox)
    );
}

#[test]
fn a_latin_layout_never_falls_back_to_the_physical_key() {
    // Dvorak: the key at the QWERTY-L position types `n`, and the one at D types `e`.
    let keymap = Keymap::for_host(HostOs::Other);
    let ctrl_n = press(
        character("n"),
        KeyCode::KEY_L,
        Modifiers::NONE.with_control(),
    );
    assert_eq!(keymap.resolve(&ctrl_n), None, "Ctrl+N is not Ctrl+L");
    let alt_e = press(character("e"), KeyCode::KEY_D, Modifiers::NONE.with_alt());
    assert_eq!(keymap.resolve(&alt_e), None, "Alt+E is not Alt+D");
}

#[test]
fn a_non_ascii_logical_key_falls_back_to_the_physical_key() {
    let keymap = Keymap::for_host(HostOs::Other);
    let alt_d_on_russian = press(character("в"), KeyCode::KEY_D, Modifiers::NONE.with_alt());
    assert_eq!(
        keymap.resolve(&alt_d_on_russian),
        Some(BrowserCommand::FocusOmnibox)
    );
}

#[test]
fn chords_match_modifiers_exactly_and_ignore_character_case() {
    let keymap = Keymap::for_host(HostOs::Other);
    let shifted = Modifiers::NONE.with_control().with_shift();
    assert_eq!(
        keymap.resolve(&press(character("L"), KeyCode::UNIDENTIFIED, shifted)),
        None
    );
    let caps_lock_ctrl_l = press(
        character("L"),
        KeyCode::UNIDENTIFIED,
        Modifiers::NONE.with_control(),
    );
    assert_eq!(
        keymap.resolve(&caps_lock_ctrl_l),
        Some(BrowserCommand::FocusOmnibox)
    );
}

#[test]
fn chord_text_parses_modifiers_and_keys() {
    let chord: KeyChord = "Ctrl+Shift+ArrowLeft".parse().unwrap();
    let expected = KeyChord::new(
        Modifiers::NONE.with_control().with_shift(),
        ChordKey::Logical(LogicalKey::ArrowLeft),
    );
    assert_eq!(chord, expected);
    let plus: KeyChord = "ctrl++".parse().unwrap();
    assert_eq!(plus, letter(Modifiers::NONE.with_control(), "+"));
    let alt_graph: KeyChord = "ctrl+altgr+l".parse().unwrap();
    let expected = letter(Modifiers::NONE.with_control().with_alt_graph(), "l");
    assert_eq!(alt_graph, expected);
}

#[test]
fn malformed_chords_are_typed_errors() {
    assert!(matches!(
        "".parse::<KeyChord>(),
        Err(KeymapError::MissingKey(_))
    ));
    assert!(matches!(
        "ctrl+".parse::<KeyChord>(),
        Err(KeymapError::MissingKey(_))
    ));
    assert!(matches!(
        "hyper+l".parse::<KeyChord>(),
        Err(KeymapError::UnknownModifier { .. })
    ));
    assert!(matches!(
        "ctrl+ll".parse::<KeyChord>(),
        Err(KeymapError::UnknownKey { .. })
    ));
}

#[test]
fn command_names_round_trip_and_unknown_names_are_typed_errors() {
    let command: BrowserCommand = "focus_omnibox".parse().unwrap();
    assert_eq!(command.to_string(), "focus_omnibox");
    assert_eq!(
        "reload_everything".parse::<BrowserCommand>(),
        Err(KeymapError::UnknownAction(ActionName::from(
            "reload_everything"
        )))
    );
}

#[test]
fn from_bindings_keeps_valid_bindings_and_reports_the_rest() {
    let (keymap, rejected) = Keymap::from_bindings(
        HostOs::Other,
        [
            KeymapBinding::new("ctrl+k", "focus_omnibox"),
            KeymapBinding::new("ctrl+", "focus_omnibox"),
            KeymapBinding::new("ctrl+j", "teleport"),
        ],
    );
    let ctrl = Modifiers::NONE.with_control();
    let ctrl_k = press(character("k"), KeyCode::KEY_K, ctrl);
    assert_eq!(keymap.resolve(&ctrl_k), Some(BrowserCommand::FocusOmnibox));
    assert_eq!(rejected.len(), 2);
    let ctrl_l = press(character("l"), KeyCode::KEY_L, ctrl);
    assert_eq!(
        keymap.resolve(&ctrl_l),
        None,
        "a valid set replaces the defaults"
    );
}

#[test]
fn an_entirely_invalid_set_keeps_the_default_keymap() {
    let (keymap, rejected) =
        Keymap::from_bindings(HostOs::Other, [KeymapBinding::new("nope+", "nothing")]);
    assert_eq!(keymap, Keymap::for_host(HostOs::Other));
    assert_eq!(rejected.len(), 1);
    assert_eq!(
        Keymap::from_bindings(HostOs::Other, []).0,
        Keymap::for_host(HostOs::Other)
    );
}

#[test]
fn positional_chords_bind_the_key_at_a_position() {
    let chord: KeyChord = "ctrl+code:l".parse().unwrap();
    let expected = KeyChord::new(
        Modifiers::NONE.with_control(),
        ChordKey::Physical(KeyCode::KEY_L),
    );
    assert_eq!(chord, expected);
    let digit: KeyChord = "alt+code:7".parse().unwrap();
    assert_eq!(
        digit,
        KeyChord::new(
            Modifiers::NONE.with_alt(),
            ChordKey::Physical(KeyCode::DIGIT7)
        )
    );
    assert!(matches!(
        "ctrl+code:".parse::<KeyChord>(),
        Err(KeymapError::UnknownKey { .. })
    ));
    assert!(matches!(
        "ctrl+code:ll".parse::<KeyChord>(),
        Err(KeymapError::UnknownKey { .. })
    ));
    assert!(matches!(
        "ctrl+code:!".parse::<KeyChord>(),
        Err(KeymapError::UnknownKey { .. })
    ));
}

#[test]
fn the_default_keymap_is_built_from_valid_binding_text() {
    let focus = [
        "ctrl+l",
        "super+l",
        "alt+d",
        "ctrl+code:l",
        "super+code:l",
        "alt+code:d",
    ]
    .map(|chord| (chord, "focus_omnibox"));
    let scroll = [
        ("arrowup", "scroll_up"),
        ("arrowdown", "scroll_down"),
        ("arrowleft", "scroll_left"),
        ("arrowright", "scroll_right"),
        ("pageup", "scroll_page_up"),
        ("pagedown", "scroll_page_down"),
        ("shift+space", "scroll_page_up"),
        ("space", "scroll_page_down"),
        ("home", "scroll_to_top"),
        ("end", "scroll_to_bottom"),
    ];
    let history = [
        ("browserback", "go_back"),
        ("browserforward", "go_forward"),
        ("mouse:back", "go_back"),
        ("mouse:forward", "go_forward"),
        ("alt+left", "go_back"),
        ("alt+right", "go_forward"),
    ];
    let reload = [
        ("f5", "reload"),
        ("browserrefresh", "reload"),
        ("ctrl+f5", "reload"),
        ("ctrl+r", "reload"),
        ("ctrl+code:r", "reload"),
        ("ctrl+shift+r", "reload"),
        ("ctrl+shift+code:r", "reload"),
    ];
    let clipboard = [
        ("ctrl+v", "paste"),
        ("ctrl+code:v", "paste"),
        ("shift+insert", "paste"),
        ("ctrl+c", "copy"),
        ("ctrl+code:c", "copy"),
        ("ctrl+insert", "copy"),
        ("ctrl+x", "cut"),
        ("ctrl+code:x", "cut"),
        ("ctrl+a", "select_all"),
        ("ctrl+code:a", "select_all"),
    ];
    let undo = [
        ("ctrl+z", "undo"),
        ("ctrl+code:z", "undo"),
        ("ctrl+shift+z", "redo"),
        ("ctrl+shift+code:z", "redo"),
        ("ctrl+y", "redo"),
        ("ctrl+code:y", "redo"),
    ];
    let defaults = focus
        .into_iter()
        .chain(clipboard)
        .chain(undo)
        .chain(scroll)
        .chain(history)
        .chain(reload)
        .chain([("escape", "stop")])
        .map(|(chord, action)| KeymapBinding::new(chord, action));
    let (keymap, rejected) = Keymap::from_bindings(HostOs::Other, defaults);
    assert!(rejected.is_empty());
    assert_eq!(keymap, Keymap::for_host(HostOs::Other));
}

fn resolved(host: HostOs, logical: LogicalKey, modifiers: Modifiers) -> Option<BrowserCommand> {
    let event = press(logical, KeyCode::UNIDENTIFIED, modifiers);
    Keymap::for_host(host).resolve(&event)
}

#[test]
fn each_host_has_its_own_history_keys() {
    let alt = Modifiers::NONE.with_alt();
    let cmd = Modifiers::NONE.with_super_key();
    let back = Some(BrowserCommand::GoBack);
    let forward = Some(BrowserCommand::GoForward);

    for host in [HostOs::Other, HostOs::Windows] {
        assert_eq!(resolved(host, LogicalKey::ArrowLeft, alt), back);
        assert_eq!(resolved(host, LogicalKey::ArrowRight, alt), forward);
        assert_eq!(resolved(host, character("["), cmd), None);
    }
    assert_eq!(resolved(HostOs::MacOs, character("["), cmd), back);
    assert_eq!(resolved(HostOs::MacOs, character("]"), cmd), forward);
    assert_eq!(resolved(HostOs::MacOs, LogicalKey::ArrowLeft, alt), None);
}

#[test]
fn the_macos_history_keys_follow_position_on_a_non_latin_layout() {
    let cmd = Modifiers::NONE.with_super_key();
    let event = press(character("х"), KeyCode::BRACKET_LEFT, cmd);

    assert_eq!(
        Keymap::for_host(HostOs::MacOs).resolve(&event),
        Some(BrowserCommand::GoBack)
    );
}

#[test]
fn the_browser_media_keys_go_back_and_forward_on_every_host() {
    for host in [HostOs::Other, HostOs::Windows, HostOs::MacOs] {
        assert_eq!(
            resolved(host, LogicalKey::BrowserBack, Modifiers::NONE),
            Some(BrowserCommand::GoBack)
        );
        assert_eq!(
            resolved(host, LogicalKey::BrowserForward, Modifiers::NONE),
            Some(BrowserCommand::GoForward)
        );
    }
}

#[test]
fn mouse_buttons_bind_with_exact_modifiers() {
    let ctrl = Modifiers::NONE.with_control();
    let (keymap, rejected) = Keymap::from_bindings(
        HostOs::Other,
        [
            KeymapBinding::new("mouse:middle", "go_back"),
            KeymapBinding::new("ctrl+mouse:right", "go_forward"),
        ],
    );

    assert!(rejected.is_empty());
    assert_eq!(
        keymap.resolve_button(PointerButton::Middle, Modifiers::NONE),
        Some(BrowserCommand::GoBack)
    );
    assert_eq!(
        keymap.resolve_button(PointerButton::Right, ctrl),
        Some(BrowserCommand::GoForward)
    );
    assert_eq!(
        keymap.resolve_button(PointerButton::Right, Modifiers::NONE),
        None
    );
    assert_eq!(keymap.resolve_button(PointerButton::Middle, ctrl), None);
}

#[test]
fn the_left_button_cannot_be_bound() {
    let (_, rejected) =
        Keymap::from_bindings(HostOs::Other, [KeymapBinding::new("mouse:left", "go_back")]);

    assert!(matches!(
        rejected.as_slice(),
        [KeymapError::UnknownKey { .. }]
    ));
}

#[test]
fn each_host_has_its_own_reload_keys() {
    let ctrl = Modifiers::NONE.with_control();
    let cmd = Modifiers::NONE.with_super_key();
    let reload = Some(BrowserCommand::Reload);
    let f5 = LogicalKey::Function(FunctionKey::new(5).unwrap());

    for host in [HostOs::Other, HostOs::Windows, HostOs::MacOs] {
        assert_eq!(resolved(host, f5.clone(), Modifiers::NONE), reload);
        assert_eq!(resolved(host, f5.clone(), ctrl), reload);
        assert_eq!(
            resolved(host, LogicalKey::BrowserRefresh, Modifiers::NONE),
            reload
        );
    }
    for host in [HostOs::Other, HostOs::Windows] {
        assert_eq!(resolved(host, character("r"), ctrl), reload);
        assert_eq!(resolved(host, character("R"), ctrl.with_shift()), reload);
        assert_eq!(resolved(host, character("r"), cmd), None);
    }
    assert_eq!(resolved(HostOs::MacOs, character("r"), cmd), reload);
    assert_eq!(
        resolved(HostOs::MacOs, character("R"), cmd.with_shift()),
        reload
    );
    assert_eq!(resolved(HostOs::MacOs, character("r"), ctrl), None);
}

#[test]
fn the_reload_letter_follows_position_on_a_non_latin_layout() {
    let ctrl = Modifiers::NONE.with_control();
    let event = press(character("к"), KeyCode::KEY_R, ctrl);

    assert_eq!(
        Keymap::for_host(HostOs::Other).resolve(&event),
        Some(BrowserCommand::Reload)
    );
}

#[test]
fn only_f1_to_f12_name_function_keys() {
    assert!("f1".parse::<KeyChord>().is_ok());
    assert!("shift+F12".parse::<KeyChord>().is_ok());
    assert!("f0".parse::<KeyChord>().is_err());
    assert!("f13".parse::<KeyChord>().is_err());
}

#[test]
fn each_host_has_its_own_clipboard_keys() {
    let commands = [
        ("v", BrowserCommand::Paste),
        ("c", BrowserCommand::Copy),
        ("x", BrowserCommand::Cut),
        ("a", BrowserCommand::SelectAll),
    ];
    let ctrl = Modifiers::NONE.with_control();
    let cmd = Modifiers::NONE.with_super_key();
    for (letter, command) in commands {
        assert_eq!(
            resolved(HostOs::Other, character(letter), ctrl),
            Some(command)
        );
        assert_eq!(
            resolved(HostOs::MacOs, character(letter), cmd),
            Some(command)
        );
        assert_eq!(resolved(HostOs::MacOs, character(letter), ctrl), None);
    }
}

#[test]
fn the_insert_keys_paste_and_copy_off_macos() {
    let shift = Modifiers::NONE.with_shift();
    let ctrl = Modifiers::NONE.with_control();
    let insert = |host, modifiers| resolved(host, LogicalKey::Insert, modifiers);

    assert_eq!(insert(HostOs::Other, shift), Some(BrowserCommand::Paste));
    assert_eq!(insert(HostOs::Other, ctrl), Some(BrowserCommand::Copy));
    assert_eq!(insert(HostOs::MacOs, shift), None);
    assert_eq!(insert(HostOs::MacOs, ctrl), None);
}

#[test]
fn the_clipboard_letters_follow_position_on_a_non_latin_layout() {
    let keymap = Keymap::for_host(HostOs::Other);
    let event = press(
        character("м"),
        KeyCode::KEY_V,
        Modifiers::NONE.with_control(),
    );

    assert_eq!(keymap.resolve(&event), Some(BrowserCommand::Paste));
}
