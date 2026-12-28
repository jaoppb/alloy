//! # `windows-fonts` — the Windows interface fonts, behind a safe API
//!
//! `SystemParametersInfoForDpi` and `RegGetValueW` are `unsafe` to call, and
//! `windows-sys` offers nothing else. This crate exists to hold those calls and
//! their safety arguments (`ADR-0037`): with `core/wayland-clipboard`, it is
//! one of the two hand-written crates without `#![forbid(unsafe_code)]`
//! (`ADR-0018` amendment), and nothing else belongs in it. Off Windows every
//! question is answered with nothing.

#![deny(unsafe_code)]

mod font;
#[cfg(not(target_os = "windows"))]
mod unsupported;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod windows;

pub use font::{SystemFontKind, WindowsFont};
#[cfg(not(target_os = "windows"))]
pub use unsupported::{system_font, text_scale_percent};
#[cfg(target_os = "windows")]
pub use windows::{system_font, text_scale_percent};
