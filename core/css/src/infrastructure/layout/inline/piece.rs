//! [`Piece`] — one measured, unbreakable stretch of an inline run, and the
//! glyphs a measurer shaped for it, placed from its left edge (ADR-0031).

use std::rc::Rc;

use graphics::{Au, FontId, FontSize, GlyphId};

use super::extent::Extent;
use super::spacing::{NO_BREAK_SPACE, Spacing};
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

/// One glyph of a piece, its pen position measured from the piece's left
/// edge, and how many of the piece's no-break spaces come before it.
#[derive(Clone, Copy)]
pub(super) struct PieceGlyph {
    face: (FontId, FontSize),
    glyph: GlyphId,
    offset: Au,
    gaps_before: i32,
}

impl PieceGlyph {
    pub(super) const fn new(
        face: (FontId, FontSize),
        glyph: GlyphId,
        offset: Au,
        gaps_before: i32,
    ) -> Self {
        Self {
            face,
            glyph,
            offset,
            gaps_before,
        }
    }

    /// This glyph moved `shift` further along its piece.
    pub(super) const fn shifted(self, shift: Au) -> Self {
        Self {
            offset: self.offset.saturating_add(shift),
            ..self
        }
    }

    /// The face and size it is drawn in.
    pub(super) const fn face(self) -> (FontId, FontSize) {
        self.face
    }

    pub(super) const fn glyph(self) -> GlyphId {
        self.glyph
    }

    pub(super) const fn offset(self) -> Au {
        self.offset
    }

    pub(super) const fn gaps_before(self) -> i32 {
        self.gaps_before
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
    /// The places justification may widen: the space itself, or each no-break
    /// space of a word.
    pub(super) gaps: i32,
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
            gaps: 0,
        }
    }

    /// This piece asking `line` of its line box.
    pub(super) fn reaching(self, line: Extent) -> Self {
        Self {
            line: Some(line),
            ..self
        }
    }

    /// This piece drawing `text` with the glyphs of `shaped`, spaced: as wide
    /// as the pen goes, as tall as the face of the first run.
    pub(super) fn drawing(self, text: &str, shaped: &ShapedText, spacing: Spacing) -> Self {
        let spaced = spacing.place(text, shaped);
        let face = shaped.metrics();
        let gaps = match self.kind {
            PieceKind::Space => 1,
            _ => spaced.no_break_spaces,
        };
        Self {
            metrics: Metrics::new(spaced.width, face.ascent(), face.descent()),
            text: Some(Rc::from(text)),
            glyphs: Rc::from(spaced.glyphs),
            gaps,
            ..self
        }
    }

    /// Whether this piece and `next`, with no space between them, share a
    /// line: two stretches of one word do, past a hyphen they need not, and a
    /// box beside them stays only when a no-break space holds it.
    pub(super) fn holds(&self, next: &Self) -> bool {
        let before = self.text.as_deref().unwrap_or_default();
        let after = next.text.as_deref().unwrap_or_default();
        if before.ends_with(NO_BREAK_SPACE) || after.starts_with(NO_BREAK_SPACE) {
            return true;
        }
        self.kind == PieceKind::Word && next.kind == PieceKind::Word && !before.ends_with('-')
    }
}
