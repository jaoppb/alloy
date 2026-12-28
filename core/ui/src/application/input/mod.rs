//! Input routing and the chrome controller that consumes it.

mod bar_pointer;
mod button_pointer;
mod input_router;
mod modifier_policy;
mod scroll_steps;
mod scrollbar_pointer;
mod ui_controller;

#[cfg(test)]
mod tests;

pub use input_router::InputRouter;
pub use ui_controller::UiController;
