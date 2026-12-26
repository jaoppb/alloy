//! The layout adapters.
//!
//! B0 shipped one — [`BlockLayout`], a minimal block-flow placeholder. B4
//! replaces it with the real box model, inline formatting context and
//! Flexbox, spread across the private modules below: [`box_model`]
//! (box-sizing and the three edges), [`margin_collapse`] (CSS 2.1 §8.3.1),
//! [`context`] (what a formatting context reads and answers), [`driver`] (the
//! explicit stack that lays boxes out without recursion, issue #167),
//! [`fragment`]
//! (a laid-out box before it knows where it is), [`inline`] (line boxes and
//! text), [`flex`] (CSS Flexbox L1), [`intrinsic`] (min-content and
//! max-content widths) and [`replaced`] (a replaced element's own box,
//! issue #83).

mod box_model;
mod context;
mod driver;
mod flex;
mod flex_children;
mod fragment;
mod inline;
mod intrinsic;
mod margin_collapse;
mod marker;
mod replaced;

pub mod block;

pub use block::BlockLayout;
pub use inline::transform_text;
