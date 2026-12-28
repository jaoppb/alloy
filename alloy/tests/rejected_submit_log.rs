//! A rejected address bar submit puts its cause, never the typed text, on the log (ADR-0014, #193).
//!
//! Its own test binary with a single test, so the process-wide subscriber is not raced.

#![allow(clippy::unwrap_used)]

use std::io;
use std::sync::{Arc, Mutex};

use alloy::application::compositor::PendingDamage;
use alloy::application::pending_title::PendingTitle;
use alloy::application::{EffectExecutor, FetchExecutor};
use browser::{BrowsingContext, FetchRequest, MarkupDiscoverer, NavigationId};
use platform::HostOs;
use tracing_subscriber::fmt::MakeWriter;
use ui::{Keymap, OmniboxTheme, UiController, UiEffects, UiRenderTree};
use window::{InputText, KeyCode, KeyEvent, KeyState, LogicalKey, Modifiers, SurfaceSize};

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for LogBuffer {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

struct NoFetch;

impl FetchExecutor for NoFetch {
    fn execute(&self, _request: FetchRequest, _navigation: NavigationId) {}

    fn discard_superseded(&self, _current: NavigationId) {}
}

#[test]
fn a_rejected_submit_warns_with_the_cause_and_not_the_typed_text() {
    let log = LogBuffer::default();
    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .finish(),
    )
    .unwrap();
    let viewport = SurfaceSize::new(800, 600).unwrap();
    let tree = UiRenderTree::build(viewport, &OmniboxTheme::DEFAULT, []).unwrap();
    let mut browsing = BrowsingContext::new(MarkupDiscoverer);
    let mut ui = UiController::new(Keymap::for_host(platform::HostOs::Other), HostOs::Other);
    let mut damage = PendingDamage::default();
    let mut title = PendingTitle::default();
    let letter = InputText::new("l").unwrap();
    let focus_address = KeyEvent::new(
        LogicalKey::Character(letter.clone()),
        KeyCode::KEY_L,
        KeyState::Pressed,
    )
    .with_modifiers(Modifiers::NONE.with_control())
    .with_text(letter);
    let enter = KeyEvent::new(LogicalKey::Enter, KeyCode::ENTER, KeyState::Pressed);
    let typed = InputText::new("https://alice:hunter2@example.com").unwrap();

    let effects: [UiEffects; 3] = [
        ui.handle_key(&tree, &focus_address),
        ui.handle_text_committed(typed),
        ui.handle_key(&tree, &enter),
    ];
    let mut edits = history::UndoManager::default();
    let mut executor = EffectExecutor::new(
        &mut browsing,
        &mut ui,
        &mut damage,
        &mut title,
        &NoFetch,
        &mut edits,
    );
    for effect in effects {
        executor.execute_ui(effect);
    }

    let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("WARN"), "no warning was logged");
    assert!(
        logged.contains("credentials embedded"),
        "the cause was not logged"
    );
    for typed_part in ["alice", "hunter2", "example.com"] {
        assert!(!logged.contains(typed_part), "the log repeats typed text");
    }
}
