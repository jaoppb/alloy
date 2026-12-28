//! Application layer for the Alloy browser.

mod bar_passes;
pub mod browser_app;
pub mod browser_services;
mod button_press;
pub mod clipboard_access;
pub mod clock;
pub mod compositor;
mod decoration;
pub mod effects;
pub mod event_loop;
pub mod fetch_channel;
mod history_saving;
pub mod history_start;
pub mod html_parse;
pub mod image_sizes;
pub mod keymap;
pub mod loop_stats;
mod marker_paint;
mod overflow_clip;
mod page_facts;
pub mod paint;
mod paint_scopes;
pub mod pending_title;
mod phase;
pub mod pipeline;
pub mod ports;
pub mod runtime_font;
mod wheel;

pub use browser_app::BrowserApp;
pub use browser_services::BrowserServices;
pub use clipboard_access::{ClipboardAccess, ClipboardReply, NoClipboard};
pub use clock::Clock;
pub use compositor::{Compositor, Damage};
pub use effects::EffectExecutor;

pub use fetch_channel::{FetchInbox, FetchOutbox, fetch_channel};
pub use history_start::{HISTORY_VARIABLE, Start, history_wanted};
pub use keymap::resolve_keymap;
pub use loop_stats::LoopStats;
pub use paint::paint_box_tree;
pub use pipeline::{
    RenderOptions, default_runtime_font_provider, render_dom, render_dom_with_font_provider,
    render_dom_with_links, render_html_to_png, render_html_with_font_provider, run_render,
};
pub use ports::{FetchExecutor, HistoryKeeper, IdlePause, ImageDecoder, KeymapSource};
pub use runtime_font::RuntimeFontProvider;
