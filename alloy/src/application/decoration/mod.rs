//! Text decoration lines (CSS Text Decoration L3 §2, issue #57): which boxes
//! decorate a fragment of text ([`boxes`]) and what each line is made of
//! ([`stroke`]).

mod boxes;
mod stroke;

pub use boxes::{DecoratingBoxes, DecorationKind};
pub use stroke::LineSpan;
