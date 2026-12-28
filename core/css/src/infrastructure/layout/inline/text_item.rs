//! [`TextSequence`] — a run of sibling text nodes laid out as one anonymous
//! box: the flex item CSS Flexbox L1 §4 wraps contiguous text in (issue #234).
//!
//! It holds text only, so it is measured and laid out on the spot: no box of it
//! is ever asked of the [`driver`](super::super::driver), and nothing nests.

use std::collections::BTreeMap;

use graphics::Au;

use super::breaking::Rules;
use super::extent::Extent;
use super::piece::Piece;
use super::{Atoms, Emitter, Setting, pieces_of, place_run, run_widths, text_entry};
use crate::application::ports::TextMeasurer;
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::infrastructure::layout::box_model;
use crate::infrastructure::layout::context::{ContentFlow, LayoutContext};
use crate::infrastructure::layout::intrinsic::Span;

/// The segmented, measured text of the run.
pub struct TextSequence {
    nodes: Vec<SnapshotId>,
    pieces: Vec<Piece>,
    /// The container's strut, which its text inherits.
    strut: Option<Extent>,
}

impl TextSequence {
    /// Measures the text of `nodes`, siblings in document order whose parent
    /// is set at `parent_font_size`.
    pub fn collect<M: TextMeasurer>(
        context: &LayoutContext<'_, M>,
        nodes: Vec<SnapshotId>,
        parent_font_size: Au,
    ) -> Result<Self, CssError> {
        let mut entries = Vec::new();
        let mut strut = None;
        for node_id in &nodes {
            let styled = context.node(*node_id)?;
            let font_size =
                box_model::font_size_of(styled.style(), context.fonts(parent_font_size));
            let setting = Setting::of(context, styled.style(), font_size, None);
            let container = styled.parent().unwrap_or(*node_id);
            strut = Some(setting.strut(context, container)?);
            let shared = Rules::of(context.node(container)?.style());
            entries.push(text_entry(styled, setting, shared));
        }
        let pieces = pieces_of(context, &entries)?;
        Ok(Self {
            nodes,
            pieces,
            strut,
        })
    }

    /// The text's min-content width — its longest word, or longest line under
    /// a `white-space` that never wraps — and its max-content width.
    pub fn widths(&self) -> Span {
        run_widths(&self.pieces, &BTreeMap::new())
    }

    /// The height of the text wrapped at `width`.
    pub fn height_at(&self, width: Au) -> Au {
        place_run(&self.pieces, width, TextAlign::Left, self.strut, None).height
    }

    /// The text nodes' fragments, wrapped at `width` and aligned by `align`.
    pub fn lay_out<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
        width: Au,
        align: TextAlign,
    ) -> Result<ContentFlow, CssError> {
        // The anonymous box does not inherit `text-overflow`.
        let placements = place_run(&self.pieces, width, align, self.strut, None);
        let mut emitter = Emitter::new(context, &placements, Atoms::new());
        for node_id in &self.nodes {
            emitter.emit_node(*node_id)?;
        }
        Ok(ContentFlow::new(placements.height, emitter.finish())
            .with_first_baseline(placements.first_baseline()))
    }
}
