//! The interface font of a Linux desktop, asked of the XDG settings portal
//! over D-Bus (issue #67, ADR-0037).
//!
//! A client of our own for the one call needed. Everything the bus sends is
//! untrusted: lengths are bounded, nothing indexes past what arrived, and one
//! deadline covers the whole exchange.

mod address;
mod client;
mod font_string;
mod wire;

use std::time::Instant;

use crate::domain::ui_font::{TextScale, UiFonts};

use self::address::BusAddress;
use self::client::Session;
use self::wire::{Reply, Value};

const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS_INTERFACE: &str = "org.freedesktop.portal.Settings";
const UNKNOWN_METHOD: &str = "org.freedesktop.DBus.Error.UnknownMethod";

/// The settings read, in the order of [`Answers`].
const KEYS: [[&str; 2]; 3] = [
    ["org.gnome.desktop.interface", "font-name"],
    ["org.gnome.desktop.interface", "text-scaling-factor"],
    ["org.kde.kdeglobals.General", "font"],
];

/// The interface font of the session's desktop, or nothing when no portal
/// answers before `deadline`.
pub(super) fn ui_fonts(deadline: Instant) -> UiFonts {
    let Some(address) = BusAddress::of_session() else {
        return UiFonts::default();
    };
    ask(&address, deadline).unwrap_or_default()
}

fn ask(address: &BusAddress, deadline: Instant) -> Option<UiFonts> {
    let mut session = Session::open(address, deadline).ok()?;
    let mut answers = Answers::read(&mut session, "ReadOne")?;
    if answers.lack_the_method() {
        // Portals before 1.17 know only the older `Read`.
        answers = Answers::read(&mut session, "Read")?;
    }
    Some(answers.into_fonts())
}

/// What the portal said for each of [`KEYS`].
struct Answers([Reply; 3]);

impl Answers {
    fn read(session: &mut Session, method: &str) -> Option<Self> {
        let [first, second, third] = KEYS.map(|key| {
            session.send_call(PORTAL_NAME, PORTAL_PATH, SETTINGS_INTERFACE, method, &key)
        });
        let serials = [first.ok()?, second.ok()?, third.ok()?];
        session.replies(serials).ok().map(Self)
    }

    fn lack_the_method(&self) -> bool {
        let [font, _, _] = &self.0;
        matches!(font, Reply::Error(name) if name == UNKNOWN_METHOD)
    }

    fn into_fonts(self) -> UiFonts {
        let [gnome, scale, kde] = self.0;
        let font = gnome
            .text()
            .and_then(font_string::from_pango)
            .or_else(|| kde.text().and_then(font_string::from_qt));
        let scale = match scale {
            Reply::Value(Value::Number(factor)) => TextScale::from_factor(factor),
            _ => TextScale::NONE,
        };
        font.map_or_else(UiFonts::default, |font| {
            UiFonts::uniform(&font.scaled(scale))
        })
    }
}

#[cfg(test)]
mod tests;
