//! Entities, value objects and typed errors of the browsing context — no
//! threads, no I/O (`ADR-0010`).

mod cache_policy;
mod document;
mod document_request;
mod effect;
mod fetch;
mod history;
mod image_store;
mod layout_report;
mod link;
mod link_target;
mod navigation;
mod page_cache;
mod regions;
mod response_headers;
mod saved_histories;
mod saved_text;
mod scroll;
mod scroll_bars;
mod section_targets;
mod shared_frames;
mod stats;
mod stylesheet_slots;
mod subresource;
mod title;

pub use cache_policy::{CachePolicy, DefaultCachePolicy, Retention, Return};
pub use document::Document;
pub use document_request::DocumentRequest;
pub use effect::{BrowserEffect, Effects};
pub use fetch::{FetchFailure, FetchPayload, FetchRequest, FetchResult, LoadedDocument};
pub use history::{DocumentKey, HISTORY_LIMIT, HistoryEntry, SessionHistory};
pub use image_store::{
    ImageBudget, ImageBudgetExceeded, ImageState, ImageStore, StoreSnapshot, image_id_of,
};
pub use layout_report::LayoutReport;
pub use link::resolve_link;
pub use link_target::{LinkTarget, LinkTargets};
pub use navigation::{NavigationId, Navigations};
#[cfg(test)]
pub(crate) use page_cache::CacheLimits;
pub(crate) use page_cache::PageCache;
pub use page_cache::{KEPT_BYTES_LIMIT, KEPT_PAGES_LIMIT};
pub use regions::{ContentRegions, RegionError};
pub use response_headers::ResponseHeaders;
pub use saved_histories::{SAVED_HISTORIES_LIMIT, SavedHistories};
pub use saved_text::{SAVED_BYTES_LIMIT, SavedHistoryError};
pub use scroll::{AxisLock, PageLayout, ScrollLocks, ScrollOffset, ScrollPosition};
pub use scroll_bars::ScrollBars;
pub use section_targets::SectionTargets;
pub use shared_frames::DecodedPicture;
pub(crate) use stats::Accepted;
pub use stats::ContextStats;
pub(crate) use stylesheet_slots::StylesheetSlots;
pub use subresource::{ImageRequest, StylesheetRequest, SubresourceRequest, Subresources};
pub use title::DocumentTitle;
