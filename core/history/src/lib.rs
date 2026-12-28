//! # `history` — going back and forth over what happened
//!
//! [`Timeline`] is a bounded list of entries and the one shown; `core/browser`
//! keeps its pages in one. [`UndoManager`] records [`Reversible`] commands on a
//! `Timeline` and hands them back to be undone or redone (`ADR-0035`).

#![forbid(unsafe_code)]

pub mod domain;

pub use domain::{Reversible, Timeline, UndoManager};
