//! [`ModifierPolicy`] — the per-OS facts of the router, chosen once.

use platform::HostOs;
use window::Modifiers;

use crate::domain::omnibox::{EditKey, Motion};

/// What Alt means for the key being routed. Option composes text on macOS, but
/// with a caret or deletion key it works by word ([`ModifierPolicy::caret_key`]).
#[derive(Clone, Copy, Debug)]
pub(super) enum AltMeaning {
    Command,
    Composer,
}

/// How the host reports modifiers (`ADR-0027`). Built from [`HostOs`] at
/// construction so routing itself never branches on the OS.
#[derive(Clone, Copy, Debug)]
pub(super) struct ModifierPolicy {
    /// Windows reports its left Ctrl+Alt, which it also accepts as `AltGr`, as
    /// plain Ctrl and Alt with no `alt_graph` bit.
    ctrl_alt_is_alt_gr: bool,
    /// macOS reports Option as Alt, and Option+letter composes text.
    alt_composes_text: bool,
    /// Where the word key takes the caret going forward.
    forward_word: Motion,
}

impl ModifierPolicy {
    pub(super) const fn for_host(host: HostOs) -> Self {
        Self {
            ctrl_alt_is_alt_gr: matches!(host, HostOs::Windows),
            alt_composes_text: matches!(host, HostOs::MacOs),
            forward_word: match host {
                HostOs::Windows => Motion::NextWord,
                _ => Motion::WordEnd,
            },
        }
    }

    /// What `key` does in a text field with `modifiers` held, when that is more
    /// than the plain key: Shift selects, the word key (Ctrl, or Option on
    /// macOS) works by word, and Command goes to the ends on macOS.
    pub(super) const fn caret_key(self, key: EditKey, modifiers: Modifiers) -> Option<EditKey> {
        let word = self.holds_word_key(modifiers);
        let line = self.alt_composes_text && modifiers.super_key();
        match key {
            EditKey::Backspace if word => Some(EditKey::DeleteTo(Motion::WordLeft)),
            EditKey::Delete if word => Some(EditKey::DeleteTo(self.forward_word)),
            EditKey::ArrowLeft => {
                self.moved(Motion::Left, Motion::WordLeft, Motion::Start, modifiers)
            }
            EditKey::ArrowRight => {
                self.moved(Motion::Right, self.forward_word, Motion::End, modifiers)
            }
            EditKey::Home if !line => {
                self.moved(Motion::Start, Motion::Start, Motion::Start, modifiers)
            }
            EditKey::End if !line => self.moved(Motion::End, Motion::End, Motion::End, modifiers),
            _ => None,
        }
    }

    const fn holds_word_key(self, modifiers: Modifiers) -> bool {
        if modifiers.alt_graph() || modifiers.super_key() {
            return false;
        }
        if self.alt_composes_text {
            return modifiers.alt() && !modifiers.control();
        }
        modifiers.control() && !modifiers.alt()
    }

    /// The movement for an arrow, Home or End: `None` for the plain key, and
    /// for modifiers that are no text field's.
    const fn moved(
        self,
        plain: Motion,
        by_word: Motion,
        to_end: Motion,
        modifiers: Modifiers,
    ) -> Option<EditKey> {
        let word = self.holds_word_key(modifiers);
        let line = self.alt_composes_text && modifiers.super_key();
        let motion = if word {
            by_word
        } else if line {
            to_end
        } else if self.holds_command_modifier(modifiers, AltMeaning::Command) {
            return None;
        } else {
            plain
        };
        if modifiers.shift() {
            return Some(EditKey::Select(motion));
        }
        if word || line {
            return Some(EditKey::Move(motion));
        }
        None
    }

    /// Exactly Ctrl+Alt on a host where that is `AltGr`. Shift never blocks.
    pub(super) const fn is_alt_gr(self, modifiers: Modifiers) -> bool {
        self.ctrl_alt_is_alt_gr && modifiers.control() && modifiers.alt() && !modifiers.super_key()
    }

    /// Whether Ctrl, Super or a command-meaning Alt is held without `AltGr`.
    pub(super) const fn holds_command_modifier(
        self,
        modifiers: Modifiers,
        alt: AltMeaning,
    ) -> bool {
        if modifiers.alt_graph() {
            return false;
        }
        let alt_is_command =
            modifiers.alt() && !(self.alt_composes_text && matches!(alt, AltMeaning::Composer));
        modifiers.control() || modifiers.super_key() || alt_is_command
    }
}
