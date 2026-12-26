//! The `tracing` target of the per-phase spans of one pump cycle (ADR-0014).
//!
//! `ALLOY_LOG=info,alloy::phase=trace` reports each span's busy time as it
//! closes. The phases are `pump` (which includes the event fold), `input`,
//! `fetch`, `chrome`, `relayout` (with `cascade`, `layout`, `paint` and
//! `raster` inside it, then `convert`), `scrollbars` when the page has any, `compose` and `present`.

/// Target of every phase span, so they can be enabled on their own.
pub const PHASE: &str = "alloy::phase";
