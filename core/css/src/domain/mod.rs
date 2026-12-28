//! Zero-I/O value objects, computed-value enums, the four boundary aggregates
//! and the one typed error of this port (`ADR-0010` §1).

pub mod color;
pub mod computed;
pub mod declaration;
pub mod dimension_value;
pub(crate) mod disclosure;
pub mod dom_snapshot;
pub mod error;
pub mod font_context;
pub mod identifier;
pub mod input_type;
pub mod language;
pub mod layout_box_tree;
pub mod length;
pub(crate) mod limits;
pub mod list_marker;
pub mod media;
pub mod node_role;
pub mod parse_notes;
pub mod replaced;
pub mod selector;
pub mod specificity;
pub mod styled_tree;
pub mod stylesheet_set;
pub mod system_font;
pub mod text;
pub mod viewport;
