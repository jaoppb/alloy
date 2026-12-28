//! # `window` — the `WindowSystem` / `Presenter` ports
//!
//! A native window and its event queue on one side (`WindowSystem`, mechanism,
//! owns the main thread), a place to blit pixels on the other (`Presenter`,
//! mechanism, may live on a render worker) — `PRD-010`, `ADR-0011`. Policy
//! (when to repaint, how to react to a resize) is Phase M's `.rhai` muscle,
//! not this crate.
//!
//! This crate names **no** engine type, no `rhai`, no `dom`, no `css`, no
//! `graphics`. It depends on `thiserror` and — only in the `winit-system`
//! build (the default) — on `winit` and `softbuffer`. The `no-engine` CI job
//! holds that line, and `no-window` (`--no-default-features`) proves it links
//! neither `winit` nor `softbuffer` at all.
//!
//! ## Layout (`ADR-0010` §1)
//!
//! - [`domain`] — zero-I/O value objects: [`WindowEvent`] / [`PointerButton`] / [`ButtonState`],
//!   [`SurfaceSize`] / [`ScaleFactor`] / [`PhysicalPosition`], [`FrameView`],
//!   [`WindowAttributes`] / [`WindowTitle`] / [`WindowId`], the keyboard
//!   vocabulary ([`KeyEvent`], [`LogicalKey`], [`KeyCode`], [`Modifiers`],
//!   [`InputText`]), [`CursorIcon`], [`ScrollDelta`] / [`ScrollMovement`], and the typed [`WindowError`] /
//!   [`WindowOperation`].
//! - [`application`] — the two ports ([`WindowSystem`], [`Presenter`],
//!   [`PumpStatus`]) and the [`conformance`] suite.
//! - [`infrastructure`] — the `winit` + `softbuffer` adapter
//!   ([`WinitSystem`], [`SoftbufferPresenter`], the `winit`-event mapping) and
//!   the headless reference ([`HeadlessWindowSystem`], [`RecordingPresenter`]).
//!
//! [`FrameView`] is deliberately not `graphics::Framebuffer`: naming that type
//! here would put `core/graphics` in this crate's dependency graph. A caller
//! that already depends on both crates (later, `alloy`) builds a `FrameView`
//! from a `graphics::Framebuffer` in one borrow, right before calling
//! [`Presenter::present`] — the seam that keeps the two ports decoupled.
//!
//! ## Threading (`ADR-0019`)
//!
//! The window event loop is the **sole owner of the main thread**.
//! [`WindowSystem`] is deliberately **not** `Send + Sync` — [`WinitSystem`]
//! must be constructed on the main thread on macOS and Windows, and stay
//! there. [`Presenter`] **is** `Send`: [`SoftbufferPresenter`] may be handed
//! to a render worker. Blocking I/O (`core/network`'s `HttpTransport`, DNS,
//! file reads) never runs on this loop's thread — that is Phase I4's
//! `alloy/src/application/event_loop/`, not this crate.
//!
//! ## `unsafe` (`ADR-0018`)
//!
//! This crate is `#![forbid(unsafe_code)]`. `winit` and `softbuffer` are the
//! row-3 nominal exception — platform windowing/surface FFI with no
//! `unsafe`-free alternative across Linux/macOS/Windows, processing no
//! attacker-controlled bytes — recorded in `unsafe-allowlist.toml`.
//!
//! ## Contract record
//!
//! This crate is the `WindowSystem` / `Presenter` port under the `ADR-0011`
//! Replaceable Port Contract, and freezes at integration point `I4`.
//! `docs/architecture/window-system-port-contract.md` records the state of
//! all seven items from that point on. A change after the freeze also needs a
//! migration note in `PRD-010`.

#![forbid(unsafe_code)]
// Every fallible function here documents its failures through the typed
// `WindowError` variant it returns; a prose `# Errors` section on each would
// restate the enum. Same call, same reason, as `core/dom/src/lib.rs:24`,
// `core/css/src/lib.rs:44` and `core/network/src/lib.rs`.
#![allow(clippy::missing_errors_doc)]

pub mod application;
pub mod domain;
pub mod infrastructure;

/// The observable version of this port's event and attribute vocabulary.
///
/// `ADR-0011` item 3. Bumped on any change a backend or a caller could
/// notice; **frozen at I4**, after which a change also needs a migration note
/// in `PRD-010`.
///
/// `1 -> 2`: `WindowSystem` gained `request_redraw` — the event loop needs an
/// explicit repaint signal so a Wayland compositor that dropped the first
/// present still gets the frame, and so expose/occlusion redraws are served.
///
/// `2 -> 3`: Added `WindowEvent::TextInput` and `WindowEvent::ControlKey`
/// to capture typed characters and logical editing keys for the omnibox (issue #44).
///
/// `3 -> 4`: One event per physical key press (`ADR-0027`, issue #112).
/// `WindowEvent::Key` is now `Key(KeyEvent)` — logical key, physical key, text,
/// modifiers and `Pressed | Repeated | Released` state in one value — and
/// `WindowEvent::TextInput` / `WindowEvent::ControlKey` are removed;
/// `WindowEvent::TextCommitted` carries IME commits only. Added `Modifiers`
/// (with `alt_graph`), `InputText`, `CursorIcon`, `LogicalKey::Character` and
/// more named keys, plus the `WindowSystem::set_title` / `set_cursor` commands.
///
/// `4 -> 5`: `WindowEvent::Scroll` is now `Scroll(ScrollDelta)`, which keeps
/// lines apart from physical pixels and holds only finite values (issue #183).
/// The sign flipped too: positive is now further down and further right.
///
/// `5 -> 6`: `WindowEvent::Scroll` is now `Scroll { delta, modifiers }`, since
/// Shift + wheel cannot be known otherwise (issue #371), and `ScrollOffset` is
/// renamed `ScrollMovement`: it is a distance, not a position.
///
/// `6 -> 7`: `WindowEvent::PointerButton` carries the `modifiers` held, so a
/// mouse button can be bound with them, and `LogicalKey` names the
/// `BrowserBack` and `BrowserForward` media keys, which were `Other` (issue #372).
///
/// `7 -> 8`: `LogicalKey` names the `BrowserRefresh` media key, which was
/// `Other` (issue #373).
///
/// `8 -> 9`: the `winit` adapter hands out its display handle
/// (`WinitSystem::display_handle`), which the clipboard adopts (#498).
///
/// `9 -> 10`: `WindowEvent::PointerButton` reports a `ButtonState`, and
/// `FocusLost` was added (issue #280).
///
/// `10 -> 11`: `WindowEvent::PointerLeft`, so that what is drawn for a hovering
/// pointer can be dropped (issue #468).
///
/// `11 -> 12`: `WindowAttributes` can ask for a minimum width (issue #499).
pub const PORT_SCHEMA_VERSION: u32 = 12;

pub use application::conformance;
pub use application::{Presenter, PumpStatus, WindowSystem};
pub use domain::attributes::{WindowAttributes, WindowId, WindowTitle};
pub use domain::cursor::CursorIcon;
pub use domain::error::{WindowError, WindowOperation};
pub use domain::event::{ButtonState, PointerButton, WindowEvent};
pub use domain::frame::FrameView;
pub use domain::function_key::FunctionKey;
pub use domain::key::KeyCode;
pub use domain::key_event::{KeyEvent, KeyState};
pub use domain::logical_key::LogicalKey;
pub use domain::modifiers::Modifiers;
pub use domain::scroll::{ScrollDelta, ScrollMovement};
pub use domain::surface::{PhysicalPosition, ScaleFactor, SurfaceSize};
pub use domain::text::InputText;
pub use infrastructure::{HeadlessWindowSystem, RecordingPresenter};

#[cfg(feature = "winit-system")]
pub use infrastructure::{SoftbufferPresenter, WinitSystem};
