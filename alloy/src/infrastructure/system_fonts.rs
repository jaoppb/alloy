//! [`HostSystemFonts`] — the [`SystemFonts`] that asks the operating system
//! (issue #67, `ADR-0037`).

use std::sync::mpsc::sync_channel;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use css::domain::computed::text_advance::{FontStyle, FontWeight};
use css::{
    DefaultSystemFonts, FamilyName, FontFamily, FontFamilyList, GenericFamily, SystemFont,
    SystemFontStyle, SystemFonts,
};
use graphics::{Au, Px};
use platform::{UiFont, UiFontQuery, UiFontRole, UiFontSlant, UiFonts};

/// The longest the event loop waits for the host, once per run (`ADR-0019`
/// amendment).
const WAIT: Duration = Duration::from_millis(100);

/// The host's interface fonts, asked when a page first names one.
///
/// The query runs on a thread of its own. Whatever has arrived when the wait
/// ends is the answer for the rest of the run, so a keyword always means the
/// same font (`ADR-0016`); a role without one is [`DefaultSystemFonts`]'.
#[derive(Debug)]
pub struct HostSystemFonts<Q> {
    query: Arc<Q>,
    answer: OnceLock<UiFonts>,
}

impl<Q> HostSystemFonts<Q> {
    /// Fonts that `query` will be asked for. Nothing is asked yet.
    #[must_use]
    pub fn new(query: Q) -> Self {
        Self {
            query: Arc::new(query),
            answer: OnceLock::new(),
        }
    }
}

impl<Q: UiFontQuery + Send + Sync + 'static> HostSystemFonts<Q> {
    /// Asks on a detached thread: a host that never answers holds neither the
    /// caller past [`WAIT`] nor the process at exit.
    fn ask(&self) -> UiFonts {
        let (answer, inbox) = sync_channel(1);
        let query = Arc::clone(&self.query);
        let now = Instant::now();
        let deadline = now.checked_add(WAIT).unwrap_or(now);
        let spawned = thread::Builder::new()
            .name("alloy-system-fonts".to_owned())
            .spawn(move || {
                // Nobody listens once the wait is over.
                let _ = answer.send(query.ui_fonts(deadline));
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "the system fonts could not be asked for");
            return UiFonts::default();
        }
        let fonts = inbox.recv_timeout(WAIT).unwrap_or_default();
        if fonts.is_empty() {
            tracing::warn!("the system named no interface font; using sans-serif");
        }
        fonts
    }
}

impl<Q: UiFontQuery + std::fmt::Debug + Send + Sync + 'static> SystemFonts for HostSystemFonts<Q> {
    fn system_font(&self, font: SystemFont) -> SystemFontStyle {
        let fonts = self.answer.get_or_init(|| self.ask());
        fonts
            .get(role_of(font))
            .and_then(style_of)
            .unwrap_or_else(|| DefaultSystemFonts.system_font(font))
    }
}

const fn role_of(font: SystemFont) -> UiFontRole {
    match font {
        SystemFont::Caption => UiFontRole::Caption,
        SystemFont::Icon => UiFontRole::Icon,
        SystemFont::Menu => UiFontRole::Menu,
        SystemFont::MessageBox => UiFontRole::MessageBox,
        SystemFont::SmallCaption => UiFontRole::SmallCaption,
        SystemFont::StatusBar => UiFontRole::StatusBar,
    }
}

/// `font` as longhands: the host's family, then `sans-serif` for a family the
/// font index cannot match.
fn style_of(font: &UiFont) -> Option<SystemFontStyle> {
    let families = [
        FontFamily::Named(FamilyName::new(font.family().as_str())?),
        FontFamily::Generic(GenericFamily::SansSerif),
    ];
    let size = Au::from_px(Px::from_f64(font.size().pixels()))?;
    let slant = match font.slant() {
        UiFontSlant::Upright => FontStyle::Normal,
        UiFontSlant::Italic => FontStyle::Italic,
    };
    let style = SystemFontStyle::new(FontFamilyList::from_families(families), size);
    let weight = FontWeight::new(font.weight().value())?;
    Some(style.with_style(slant).with_weight(weight))
}

#[cfg(test)]
mod tests;
