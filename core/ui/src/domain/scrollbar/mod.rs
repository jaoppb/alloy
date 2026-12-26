//! The page's scrollbars (#468): their theme, where their parts are, and what a
//! press on them asks for. Each sits in its own strip beside the page.

mod action;
mod axis_bar;
mod press;
mod scrollbars;
mod theme;

#[cfg(test)]
mod tests;

pub use action::{ARROW_STEP, BarAction};
pub use axis_bar::{AxisBar, Span};
pub use press::ScrollbarPress;
pub use scrollbars::{BarHighlight, BarSpot, ScrollbarPart, Scrollbars};
pub use theme::ScrollbarTheme;
