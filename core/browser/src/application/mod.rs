//! The browsing context and the ports it runs on (`ADR-0010`).

mod browsing_context;
mod document_elements;
mod error_page;
mod stylesheet;
mod subresource;
mod title;

pub use browsing_context::BrowsingContext;
pub(crate) use document_elements::document_elements;
pub use error_page::{ErrorPageError, error_page};
pub use stylesheet::{StylesheetRejected, parse_author_stylesheet};
pub use subresource::{SubresourceDiscoverer, document_base_url};
pub(crate) use title::document_title;
