//! [`Keymap`] — chord → command bindings, as data.

use std::collections::HashMap;

use platform::HostOs;
use window::{KeyEvent, Modifiers, PointerButton};

use super::{BrowserCommand, KeyChord, KeymapBinding, KeymapError};

/// What Alloy binds out of the box on every host, in the same text a script
/// supplies: by logical key, and by position for layouts whose logical key is
/// not Latin. No Ctrl+Alt chord, so Windows' left Ctrl+Alt (`AltGr`) still types.
const SHARED_BINDINGS: [(&str, &str); 24] = [
    ("ctrl+l", "focus_omnibox"),
    ("super+l", "focus_omnibox"),
    ("alt+d", "focus_omnibox"),
    ("ctrl+code:l", "focus_omnibox"),
    ("super+code:l", "focus_omnibox"),
    ("alt+code:d", "focus_omnibox"),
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
    ("browserback", "go_back"),
    ("browserforward", "go_forward"),
    ("mouse:back", "go_back"),
    ("mouse:forward", "go_forward"),
    ("f5", "reload"),
    ("browserrefresh", "reload"),
    // A browser's "reload ignoring the cache". There is no cache to ignore, so
    // it is a plain reload until #510 adds one and a hard reload with it.
    ("ctrl+f5", "reload"),
    // With the address bar focused Escape cancels editing instead.
    ("escape", "stop"),
];

const MACOS_BINDINGS: [(&str, &str); 20] = [
    ("cmd+[", "go_back"),
    ("cmd+]", "go_forward"),
    ("cmd+code:[", "go_back"),
    ("cmd+code:]", "go_forward"),
    ("cmd+r", "reload"),
    ("cmd+code:r", "reload"),
    // Plain reload until #510, as Ctrl+F5 above.
    ("cmd+shift+r", "reload"),
    ("cmd+shift+code:r", "reload"),
    ("cmd+v", "paste"),
    ("cmd+code:v", "paste"),
    ("cmd+c", "copy"),
    ("cmd+code:c", "copy"),
    ("cmd+x", "cut"),
    ("cmd+code:x", "cut"),
    ("cmd+a", "select_all"),
    ("cmd+code:a", "select_all"),
    ("cmd+z", "undo"),
    ("cmd+code:z", "undo"),
    ("cmd+shift+z", "redo"),
    ("cmd+shift+code:z", "redo"),
];

const OTHER_BINDINGS: [(&str, &str); 22] = [
    ("alt+left", "go_back"),
    ("alt+right", "go_forward"),
    ("ctrl+r", "reload"),
    ("ctrl+code:r", "reload"),
    // Plain reload until #510, as Ctrl+F5 above.
    ("ctrl+shift+r", "reload"),
    ("ctrl+shift+code:r", "reload"),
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
    ("ctrl+z", "undo"),
    ("ctrl+code:z", "undo"),
    ("ctrl+shift+z", "redo"),
    ("ctrl+shift+code:z", "redo"),
    ("ctrl+y", "redo"),
    ("ctrl+code:y", "redo"),
];

/// Chord → [`BrowserCommand`]. Resolved in Rust on every key press; a script
/// only ever supplies the bindings once, at init or reload (`ADR-0027`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    bindings: HashMap<KeyChord, BrowserCommand>,
}

impl Keymap {
    /// Builds a keymap from unvalidated bindings, and returns why each
    /// rejected binding was left out. A malformed chord or an unknown action
    /// rejects that binding alone; a later binding of the same chord replaces
    /// an earlier one. When no binding is valid the keymap is
    /// [`Keymap::for_host`], so a bad script never leaves the browser without
    /// shortcuts (`ADR-0004`).
    #[must_use]
    pub fn from_bindings(
        host: HostOs,
        bindings: impl IntoIterator<Item = KeymapBinding>,
    ) -> (Self, Vec<KeymapError>) {
        let (keymap, rejected) = Self::parse_all(bindings);
        if keymap.bindings.is_empty() {
            return (Self::for_host(host), rejected);
        }
        (keymap, rejected)
    }

    /// The default bindings on `host`.
    #[must_use]
    pub fn for_host(host: HostOs) -> Self {
        let host_bindings: &[(&str, &str)] = match host {
            HostOs::MacOs => &MACOS_BINDINGS,
            _ => &OTHER_BINDINGS,
        };
        let defaults = SHARED_BINDINGS
            .iter()
            .chain(host_bindings)
            .map(|(chord, action)| KeymapBinding::new(chord, action));
        Self::parse_all(defaults).0
    }

    /// The command bound to a press of `button` with `modifiers` held.
    #[must_use]
    pub fn resolve_button(
        &self,
        button: PointerButton,
        modifiers: Modifiers,
    ) -> Option<BrowserCommand> {
        self.bindings
            .get(&KeyChord::of_button(button, modifiers))
            .copied()
    }

    /// The command bound to `event`'s chord: the logical key is tried first,
    /// then, for a non-ASCII logical key only, the physical key.
    #[must_use]
    pub fn resolve(&self, event: &KeyEvent) -> Option<BrowserCommand> {
        let logical = self.bindings.get(&KeyChord::logical_of(event));
        let physical = || {
            let chord = KeyChord::physical_of(event)?;
            self.bindings.get(&chord)
        };
        logical.or_else(physical).copied()
    }

    fn parse_all(bindings: impl IntoIterator<Item = KeymapBinding>) -> (Self, Vec<KeymapError>) {
        let mut keymap = Self {
            bindings: HashMap::default(),
        };
        let mut rejected = Vec::new();
        for binding in bindings {
            match Self::parse(&binding) {
                Ok((chord, command)) => {
                    keymap.bindings.insert(chord, command);
                }
                Err(error) => rejected.push(error),
            }
        }
        (keymap, rejected)
    }

    fn parse(binding: &KeymapBinding) -> Result<(KeyChord, BrowserCommand), KeymapError> {
        Ok((
            binding.chord().as_str().parse()?,
            binding.action().as_str().parse()?,
        ))
    }
}
