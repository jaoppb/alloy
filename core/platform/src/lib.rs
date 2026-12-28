//! # `platform` — the host operating system, behind one port
//!
//! Every `#[cfg(target_os = …)]` branch and every OS environment lookup
//! (`HOME`, `WINDIR`, `LOCALAPPDATA`) the browser needs lives here, so the
//! subsystem crates ask a question ("where are fonts installed?") instead of
//! encoding per-OS answers themselves (`ADR-0022`).
//!
//! This crate depends on no other layer of the workspace; any crate may depend
//! on it. Its few dependencies are each for one OS: `objc2-app-kit` on macOS
//! and `windows-fonts`, which holds the Windows calls, on Windows (ADR-0037).
//!
//! ## Layout (`ADR-0010` §1)
//!
//! - [`domain`] — zero-I/O value objects: [`GenericFamily`],
//!   [`FontDirectories`], [`FontCandidates`], [`UiFonts`].
//! - [`application`] — the [`FontLocator`] and [`UiFontQuery`] ports.
//! - [`infrastructure`] — [`HostPlatform`], the adapter for the OS this binary
//!   was built for. Its per-OS modules are the only `target_os` dispatch in
//!   the workspace.

#![forbid(unsafe_code)]

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::{FontLocator, UiFontQuery};
pub use domain::font::{FontCandidates, FontDirectories, GenericFamily};
pub use domain::host_os::HostOs;
pub use domain::ui_font::{
    TextScale, UiFont, UiFontFamily, UiFontRole, UiFontSize, UiFontSlant, UiFontWeight, UiFonts,
};
pub use infrastructure::HostPlatform;
