//! Alloy browser library.
//!
//! Provides the headless render pipeline (`render_html_to_png`, `run_render`),
//! display list generation (`paint_box_tree`), the native-window event loop
//! (`BrowserApp`, v0.5 Phase I4), error types, and logging.

#![forbid(unsafe_code)]
#![allow(clippy::missing_errors_doc)]

pub mod application;
pub mod composition;
pub mod error;
pub mod infrastructure;
pub mod logging;

pub use application::browser_services::BrowserServices;
pub use application::paint::paint_box_tree;
pub use application::pipeline::{
    RenderOptions, default_runtime_font_provider, render_dom, render_dom_with_font_provider,
    render_dom_with_links, render_html_to_png, render_html_with_font_provider, run_render,
};
pub use application::runtime_font::RuntimeFontProvider;
pub use application::{
    BrowserApp, ClipboardAccess, ClipboardReply, Compositor, Damage, HISTORY_VARIABLE,
    HistoryKeeper, KeymapSource, LoopStats, NoClipboard, Start, history_wanted, resolve_keymap,
};
pub use composition::initial_window_attributes;
pub use error::AlloyError;
pub use infrastructure::software_compositor;
