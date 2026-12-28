//! Value objects of the region seam — no behavior beyond identity (`ADR-0010`).

mod content_region;
mod content_scroll;
mod context_id;
mod layout_epoch;
mod region_id;

pub use content_region::ContentRegion;
pub use content_scroll::{AxisScroll, ContentScroll, ScrollAxis};
pub use context_id::ContextId;
pub use layout_epoch::LayoutEpoch;
pub use region_id::RegionId;
