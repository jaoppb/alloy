//! The three [`crate::application::FontProvider`] adapters (v0.5 B3).

pub mod catalog;
mod face_store;
mod glyph_cache;
mod index;
mod matching;
mod sfnt;
pub mod synthetic;
pub mod system_provider;
pub mod ttf_provider;
mod window;

pub use catalog::{FontCatalog, GenericFamily};
pub use synthetic::SyntheticFontProvider;
pub use system_provider::SystemFontProvider;
pub use ttf_provider::TtfParserProvider;
