//! [`TextSequence`] — a run of sibling text nodes laid out as one anonymous
//! box: the flex item CSS Flexbox L1 §4 wraps contiguous text in (issue #234).
//!
//! It holds text only, so it is measured and laid out on the spot: no box of it
//! is ever asked of the [`driver`](super::super::driver), and nothing nests.

use graphics::Au;

use super::{Atoms, Emitter, Piece, collect_text, fill_lines, place_run};
use crate::application::ports::TextMeasurer;
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::infrastructure::layout::box_model;
use crate::infrastructure::layout::context::{ContentFlow, LayoutContext};

/// The segmented, measured text of the run.
pub struct TextSequence {
    nodes: Vec<SnapshotId>,
    pieces: Vec<Piece>,
}

impl TextSequence {
    /// Measures the text of `nodes`, siblings in document order whose parent
    /// is set at `parent_font_size`.
    pub fn collect<M: TextMeasurer>(
        context: &LayoutContext<'_, M>,
        nodes: Vec<SnapshotId>,
        parent_font_size: Au,
    ) -> Result<Self, CssError> {
        let mut pieces = Vec::new();
        for node_id in &nodes {
            let styled = context.node(*node_id)?;
            let font_size = box_model::font_size_of(styled.style(), parent_font_size);
            collect_text(context, styled, font_size, &mut pieces)?;
        }
        Ok(Self { nodes, pieces })
    }

    /// The width of the text when no line has to wrap.
    pub fn max_content_width(&self) -> Au {
        self.widest_line(Au::from_raw(i32::MAX))
    }

    /// The width of the text when every line wraps wherever it may: its
    /// longest word, or longest line under a `white-space` that never wraps.
    pub fn min_content_width(&self) -> Au {
        self.widest_line(Au::ZERO)
    }

    fn widest_line(&self, limit: Au) -> Au {
        fill_lines(&self.pieces, limit)
            .iter()
            .fold(Au::ZERO, |widest, line| widest.larger(line.width))
    }

    /// The height of the text wrapped at `width`.
    pub fn height_at(&self, width: Au) -> Au {
        place_run(&self.pieces, width, TextAlign::Left).height
    }

    /// The text nodes' fragments, wrapped at `width` and aligned by `align`.
    pub fn lay_out<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
        width: Au,
        align: TextAlign,
    ) -> Result<ContentFlow, CssError> {
        let placements = place_run(&self.pieces, width, align);
        let mut emitter = Emitter::new(context, &placements, Atoms::new());
        for node_id in &self.nodes {
            emitter.emit_node(*node_id)?;
        }
        Ok(ContentFlow::new(placements.height, emitter.finish()))
    }
}
