//! Resource ceilings on one tag (contract §5.5, issue #166).
//!
//! Sizes are UTF-8 bytes and every maximum is inclusive. What goes past one is dropped, never
//! truncated, and reported. There is deliberately no ceiling on nesting depth, document size or
//! the length of text, comments and raw text.

/// Longest tag name kept; a longer one drops the tag and keeps its content.
pub const MAX_TAG_NAME_BYTES: usize = 1024;

/// Longest attribute name kept; a longer one drops the attribute.
pub const MAX_ATTRIBUTE_NAME_BYTES: usize = 1024;

/// Longest attribute value kept (after character references are resolved); a longer one drops
/// the attribute. Generous because `data:` URLs reach megabytes.
pub const MAX_ATTRIBUTE_VALUE_BYTES: usize = 16 * 1024 * 1024;

/// Most attributes kept on one tag; later ones are dropped.
pub const MAX_ATTRIBUTES_PER_TAG: usize = 1024;
