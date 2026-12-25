//! Entities, value objects and typed errors of the browsing context — no
//! threads, no I/O (`ADR-0010`).

mod document;
mod document_request;
mod effect;
mod fetch;
mod image_store;
mod link;
mod link_target;
mod navigation;
mod regions;
mod shared_frames;
mod stats;
mod subresource;
mod title;

pub use document::Document;
pub use document_request::DocumentRequest;
pub use effect::{BrowserEffect, Effects};
pub use fetch::{FetchFailure, FetchPayload, FetchRequest, FetchResult, LoadedDocument};
pub use image_store::{
    ImageBudget, ImageBudgetExceeded, ImageState, ImageStore, StoreSnapshot, image_id_of,
};
pub use link::LinkDestination;
pub use link_target::{LinkTarget, LinkTargets};
pub use navigation::{NavigationId, Navigations};
pub use regions::{ContentRegions, RegionError};
pub(crate) use stats::Accepted;
pub use stats::ContextStats;
pub use subresource::{ImageRequest, StylesheetRequest, SubresourceRequest, Subresources};
pub use title::DocumentTitle;
