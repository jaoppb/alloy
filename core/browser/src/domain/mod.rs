//! Entities, value objects and typed errors of the browsing context — no
//! threads, no I/O (`ADR-0010`).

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
mod regions;
mod scroll;
mod section_targets;
mod shared_frames;

pub use shared_frames::DecodedPicture;
mod stats;
mod subresource;
mod title;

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
pub use regions::{ContentRegions, RegionError};
pub use scroll::{AxisLock, PageLayout, ScrollLocks, ScrollOffset, ScrollPosition};
pub use section_targets::SectionTargets;
pub(crate) use stats::Accepted;
pub use stats::ContextStats;
pub use subresource::{ImageRequest, StylesheetRequest, SubresourceRequest, Subresources};
pub use title::DocumentTitle;
