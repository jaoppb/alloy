//! [`Piece`] — one measured, unbreakable stretch of an inline run, and the
//! glyphs a measurer shaped for it, placed from its left edge (ADR-0030).

use std::rc::Rc;

use graphics::{Au, FontId, GlyphId};

use super::extent::Extent;
use crate::domain::computed::inline_style::WhiteSpace;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::text::ShapedText;

/// What a piece of segmented text is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PieceKind {
    /// Ink: a word, or a whole preserved line under `white-space: pre`.
    Word,
    /// A single space between two words — a soft wrap opportunity.
    Space,
    /// A `\n` under `white-space: pre` or a `<br>` — a mandatory break.
    Break,
    /// An atomic inline (`inline-block`): placed like a word, never split.
    Atomic,
    /// Where an inline box with no content sits.
    Mark,
}

/// A piece's room on its line: how wide, and how far it reaches above and
/// below the baseline.
#[derive(Clone, Copy)]
pub(super) struct Metrics {
    width: Au,
    ascent: Au,
    descent: Au,
}

impl Metrics {
    pub(super) const ZERO: Self = Self::new(Au::ZERO, Au::ZERO, Au::ZERO);

    pub(super) const fn new(width: Au, ascent: Au, descent: Au) -> Self {
        Self {
            width,
            ascent,
            descent,
        }
    }

    /// A box sitting on the baseline: an atomic inline, on its bottom margin
    /// edge (CSS 2.1 §10.8.1).
    pub(super) const fn on_baseline(width: Au, height: Au) -> Self {
        Self::new(width, height, Au::ZERO)
    }

    pub(super) const fn width(self) -> Au {
        self.width
    }

    pub(super) const fn ascent(self) -> Au {
        self.ascent
    }

    pub(super) const fn height(self) -> Au {
        self.ascent.saturating_add(self.descent)
    }
}

/// One glyph of a piece, its pen position measured from the piece's left edge.
#[derive(Clone, Copy)]
pub(super) struct PieceGlyph {
    font: FontId,
    glyph: GlyphId,
    offset: Au,
}

impl PieceGlyph {
    pub(super) const fn font(self) -> FontId {
        self.font
    }

    pub(super) const fn glyph(self) -> GlyphId {
        self.glyph
    }

    pub(super) const fn offset(self) -> Au {
        self.offset
    }
}

/// One measured piece of an inline run, with the text it draws — `None` for
/// an atomic inline and a forced break, which draw none.
#[derive(Clone)]
pub(super) struct Piece {
    pub(super) node: SnapshotId,
    pub(super) kind: PieceKind,
    /// The piece's own box: its width, and the content area around the
    /// baseline that its fragment covers.
    pub(super) metrics: Metrics,
    /// What the piece asks of its line box's height; `None` for a mark, which
    /// asks nothing.
    pub(super) line: Option<Extent>,
    pub(super) white_space: WhiteSpace,
    pub(super) text: Option<Rc<str>>,
    pub(super) glyphs: Rc<[PieceGlyph]>,
}

impl Piece {
    /// A piece that draws nothing.
    pub(super) fn blank(
        node: SnapshotId,
        kind: PieceKind,
        metrics: Metrics,
        white_space: WhiteSpace,
    ) -> Self {
        Self {
            node,
            kind,
            metrics,
            line: None,
            white_space,
            text: None,
            glyphs: Rc::from([]),
        }
    }

    /// This piece asking `line` of its line box.
    pub(super) fn reaching(self, line: Extent) -> Self {
        Self {
            line: Some(line),
            ..self
        }
    }

    /// This piece drawing `text` with the glyphs of `shaped`: as wide as
    /// their advances, as tall as the face of the first run. `.notdef` moves
    /// the pen and is not placed.
    pub(super) fn drawing(self, text: &str, shaped: &ShapedText) -> Self {
        let mut pen = Au::ZERO;
        let mut glyphs = Vec::new();
        for run in shaped.runs() {
            for glyph in run.glyphs() {
                if glyph.glyph() != GlyphId::NOTDEF {
                    glyphs.push(PieceGlyph {
                        font: run.font(),
                        glyph: glyph.glyph(),
                        offset: pen,
                    });
                }
                pen = pen.saturating_add(glyph.advance());
            }
        }
        let face = shaped.metrics();
        Self {
            metrics: Metrics::new(pen, face.ascent(), face.descent()),
            text: Some(Rc::from(text)),
            glyphs: Rc::from(glyphs),
            ..self
        }
    }
}
