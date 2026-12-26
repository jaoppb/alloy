//! Omnibox controller, painter and their tests.

mod controller;
mod paint;
mod view;

#[cfg(test)]
mod tests;

pub use controller::OmniboxController;
pub use paint::{OmniboxPainter, compute_cursor_offset, paint_omnibox, paint_omnibox_with_theme};

pub use view::BarLayout;
pub(crate) use view::BarView;
