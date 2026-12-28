//! [`Piece`] — one measured, unbreakable stretch of an inline run, and the
//! glyphs a measurer shaped for it, placed from its left edge (ADR-0031).

use core::ops::Range;
use std::rc::Rc;

use graphics::{Au, FaceMetrics, FontId, FontSize, GlyphId};

use super::breaking::Join;
use super::extent::Extent;
use super::spacing::{SOFT_HYPHEN, Slice, Spaced};
use crate::domain::computed::inline_style::WhiteSpace;
use crate::domain::dom_snapshot::SnapshotId;

/// What a piece of segmented text is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PieceKind {
    /// Ink: a word, or the part of one a line may break after.
    Word,
    /// Spaces: one collapsed space, or a preserved run of them.
    Space { trailing: Trailing },
    /// A preserved tab, which runs to the next multiple of `step` from the
    /// start of its line.
    Tab { step: Au, trailing: Trailing },
    /// A `\n` under `white-space: pre` or a `<br>` — a mandatory break.
    Break,
    /// An atomic inline (`inline-block`): placed like a word, never split.
    Atomic,
    /// Where an inline box with no content sits.
    Mark,
    /// What an ellipsis removed (CSS Overflow L3 §4): a mark left `at` the
    /// place it was, so a link to it still has somewhere to go.
    Removed { at: Au },
}

/// What becomes of white space a line ends in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Trailing {
    /// Collapsed space: dropped, at a line's start as at its end.
    Trimmed,
    /// Preserved space of text that wraps: it stays, and alignment,
    /// justification and min-content do not see it.
    Hangs,
    /// Preserved space of text that never wraps: as any other content.
    Stands,
}

impl Trailing {
    pub(super) const fn of(white_space: WhiteSpace) -> Self {
        if white_space.collapses_spaces() {
            return Self::Trimmed;
        }
        if white_space.allows_soft_wrap() {
            return Self::Hangs;
        }
        Self::Stands
    }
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

    pub(super) const fn with_width(self, width: Au) -> Self {
        Self { width, ..self }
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

    /// This glyph as a later piece of its word holds it: moved `shift`, with
    /// the `gaps` of the pieces before no longer counted.
    pub(super) const fn rebased(self, shift: Au, gaps: i32) -> Self {
        Self {
            offset: self.offset.saturating_add(shift),
            gaps_before: self.gaps_before.saturating_sub(gaps),
            ..self
        }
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
    /// Whether a line may break before it.
    pub(super) join: Join,
    pub(super) text: Option<Rc<str>>,
    pub(super) glyphs: Rc<[PieceGlyph]>,
    /// The hyphen to add when a line breaks after the piece.
    pub(super) hyphen: Option<Rc<Slice>>,
    /// The places justification may widen: the space itself, or each no-break
    /// space of a word.
    pub(super) gaps: i32,
    /// The shaped word or spaces this piece is the bytes of, which an ellipsis
    /// cuts it by; `None` for one that is only removed whole.
    source: Option<(Rc<Spaced>, Range<usize>)>,
}

impl Piece {
    /// A piece that draws nothing, held to what precedes it.
    pub(super) fn blank(node: SnapshotId, kind: PieceKind, metrics: Metrics) -> Self {
        Self {
            node,
            kind,
            metrics,
            line: None,
            join: Join::Held,
            text: None,
            glyphs: Rc::from([]),
            hyphen: None,
            gaps: 0,
            source: None,
        }
    }

    /// This piece asking `line` of its line box.
    pub(super) fn reaching(self, line: Extent) -> Self {
        Self {
            line: Some(line),
            ..self
        }
    }

    /// This piece with `join` before it.
    pub(super) fn joined(self, join: Join) -> Self {
        Self { join, ..self }
    }

    /// This piece drawing `text` as `slice` places it: as wide as the pen
    /// goes, as tall as `face`.
    pub(super) fn drawing(self, text: &str, slice: Slice, face: FaceMetrics) -> Self {
        let gaps = match self.kind {
            PieceKind::Space { .. } => i32::try_from(text.len()).unwrap_or(i32::MAX),
            PieceKind::Tab { .. } => 0,
            _ => slice.no_break_spaces,
        };
        Self {
            metrics: Metrics::new(slice.width, face.ascent(), face.descent()),
            text: Some(Rc::from(text)),
            glyphs: Rc::from(slice.glyphs),
            gaps,
            ..self
        }
    }

    /// This piece drawing the clusters of `spaced` that start in `bytes`.
    pub(super) fn sourced(self, spaced: &Rc<Spaced>, bytes: Range<usize>) -> Self {
        Self {
            source: Some((Rc::clone(spaced), bytes)),
            ..self
        }
    }

    /// Whether it takes a place on its line that an ellipsis can remove.
    pub(super) const fn is_content(&self) -> bool {
        !matches!(
            self.kind,
            PieceKind::Mark | PieceKind::Break | PieceKind::Removed { .. }
        )
    }

    /// Where this piece may be cut short: how many bytes of its text stay, and
    /// how wide that is. None for one that goes or stays whole.
    pub(super) fn cluster_cuts(&self) -> impl Iterator<Item = (usize, Au)> + '_ {
        self.source.iter().flat_map(|(spaced, bytes)| {
            spaced.cluster_ends(bytes.clone()).map(move |end| {
                let width = spaced.width(bytes.start..end);
                (end.saturating_sub(bytes.start), width)
            })
        })
    }

    /// The first `length` bytes of this piece's text, and no hyphen.
    pub(super) fn cut_to(&self, length: usize) -> Self {
        let Some((spaced, bytes)) = &self.source else {
            return self.clone();
        };
        let end = bytes.start.saturating_add(length);
        let slice = spaced.slice(bytes.start..end);
        let text = self.text.as_deref().and_then(|text| text.get(..length));
        Self {
            metrics: self.metrics.with_width(slice.width),
            text: text.map(Rc::from),
            glyphs: Rc::from(slice.glyphs),
            hyphen: None,
            ..self.clone()
        }
    }

    /// The mark this piece leaves `at` where it was.
    pub(super) fn removed(&self, at: Au) -> Self {
        let kind = PieceKind::Removed { at };
        Self::blank(self.node, kind, Metrics::ZERO)
    }

    /// Whether white space, or a mark, that a line may end in without it.
    pub(super) const fn may_trail(&self) -> bool {
        match self.kind {
            PieceKind::Mark => true,
            PieceKind::Space { trailing } | PieceKind::Tab { trailing, .. } => {
                !matches!(trailing, Trailing::Stands)
            }
            _ => false,
        }
    }

    pub(super) const fn is_trimmed_space(&self) -> bool {
        matches!(
            self.kind,
            PieceKind::Space {
                trailing: Trailing::Trimmed
            }
        )
    }

    pub(super) fn ends_in_soft_hyphen(&self) -> bool {
        self.text
            .as_deref()
            .is_some_and(|text| text.ends_with(SOFT_HYPHEN))
    }

    /// Where the pen is after this piece, from `pen`, and the width that
    /// takes: its own, or for a tab the way to the next stop.
    pub(super) const fn width_from(&self, pen: Au) -> Au {
        let PieceKind::Tab { step, .. } = self.kind else {
            return self.metrics.width();
        };
        let Some(past) = pen.raw().checked_rem(step.raw()) else {
            return Au::ZERO;
        };
        step.saturating_sub(Au::from_raw(past))
    }

    /// The furthest pen position from which this piece ends at or before
    /// `end`: [`Self::width_from`] the other way round.
    pub(super) const fn furthest_pen(&self, end: Au) -> Au {
        let PieceKind::Tab { step, .. } = self.kind else {
            return end.saturating_sub(self.metrics.width());
        };
        let apart = step.raw().saturating_abs();
        let Some(stops) = end.raw().checked_div_euclid(apart) else {
            return end;
        };
        // A negative spacing may outweigh the space and turn the step round.
        let stops = stops.saturating_sub(step.raw().signum()).saturating_add(1);
        Au::from_raw(stops.saturating_mul(apart).saturating_sub(1))
    }

    /// This piece ending a line at its soft hyphen, the hyphen shown.
    pub(super) fn hyphenated(&self) -> Self {
        let Some(hyphen) = &self.hyphen else {
            return self.clone();
        };
        let width = self.metrics.width();
        let added = hyphen.glyphs.iter().map(|glyph| glyph.shifted(width));
        Self {
            metrics: self.metrics.with_width(width.saturating_add(hyphen.width)),
            glyphs: self.glyphs.iter().copied().chain(added).collect(),
            hyphen: None,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_furthest_pen_is_the_last_one_from_which_a_piece_still_ends_in_time() {
        let node = SnapshotId::from_index(0);
        let tab = |step| PieceKind::Tab {
            step: Au::from_raw(step),
            trailing: Trailing::Stands,
        };
        let word = Metrics::new(Au::from_raw(7), Au::ZERO, Au::ZERO);
        for kind in [tab(10), tab(-10), tab(0), PieceKind::Word] {
            let piece = Piece::blank(node, kind, word);
            for end in 20..45 {
                let furthest = piece.furthest_pen(Au::from_raw(end)).raw();
                for pen in 0..80 {
                    let after = pen + piece.width_from(Au::from_raw(pen)).raw();
                    assert_eq!(after <= end, pen <= furthest, "{end} from {pen}");
                }
            }
        }
    }
}
