//! # `wayland-clipboard` — the Wayland clipboard, behind a safe API
//!
//! `smithay-clipboard` adopts the window system's `wl_display` through a raw
//! pointer, so building it is `unsafe`. This crate exists to hold that one call
//! and its safety argument (`ADR-0033`): it is the only hand-written crate in the
//! workspace without `#![forbid(unsafe_code)]` (`ADR-0018` amendment), and
//! nothing else belongs in it. It is also where the clipboard's `target_os`
//! branch lives, so no consumer has one.

#![deny(unsafe_code)]

#[cfg(target_os = "linux")]
mod bound;
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod linux;
#[cfg(not(target_os = "linux"))]
mod unsupported;

#[cfg(target_os = "linux")]
pub use linux::WaylandClipboard;
#[cfg(not(target_os = "linux"))]
pub use unsupported::WaylandClipboard;
