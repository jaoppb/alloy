//! # `browser` — the browsing context
//!
//! Everything `alloy`'s former `Session` (`BrowserApp` since #115) knew about *the document*: the DOM
//! tree, its base URL, the fetched stylesheets and images, the clickable link
//! regions of the last layout, and which navigation is the current one. It is
//! a **pure state machine** (#110 decision 4): commands go in, [`BrowserEffect`]s
//! come out, and `alloy`'s executor does the threads, the sockets and the
//! omnibox. Nothing here spawns, sleeps, or touches a transport — an
//! `arch-lint.toml` rule keeps it that way — so every behaviour is testable
//! without a clock.
//!
//! Sibling of `core/ui` (`ADR-0026`): neither depends on the other.
//!
//! ## Layout (`ADR-0010` §1)
//!
//! - [`domain`] — ids, documents, requests, effects, typed errors.
//! - [`application`] — the [`BrowsingContext`] and the [`SubresourceDiscoverer`] port.
//! - [`infrastructure`] — [`MarkupDiscoverer`], the tag-based adapter.

#![forbid(unsafe_code)]

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::{
    BrowsingContext, ErrorPageError, StylesheetRejected, SubresourceDiscoverer, document_base_url,
    error_page, parse_author_stylesheet,
};
pub use domain::{
    AxisLock, BrowserEffect, ContextStats, DecodedPicture, Document, DocumentRequest,
    DocumentTitle, Effects, FetchFailure, FetchPayload, FetchRequest, FetchResult, HISTORY_LIMIT,
    HistoryEntry, ImageBudget, ImageBudgetExceeded, ImageRequest, ImageStore, LayoutReport,
    LinkTarget, LinkTargets, LoadedDocument, NavigationId, Navigations, PageLayout, RegionError,
    ScrollBars, ScrollLocks, ScrollOffset, ScrollPosition, SectionTargets, SessionHistory,
    StoreSnapshot, StylesheetRequest, SubresourceRequest, Subresources, resolve_link,
};
pub use domain::{
    CachePolicy, DefaultCachePolicy, KEPT_BYTES_LIMIT, KEPT_PAGES_LIMIT, ResponseHeaders,
    Retention, Return,
};
pub use domain::{ImageState, image_id_of};
pub use domain::{SAVED_BYTES_LIMIT, SAVED_HISTORIES_LIMIT, SavedHistories, SavedHistoryError};
pub use infrastructure::MarkupDiscoverer;
