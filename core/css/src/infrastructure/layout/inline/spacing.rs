//! [`Spacing`] — `letter-spacing` and `word-spacing` added to the natural
//! advances of shaped text, giving each glyph its place, and [`Spaced`] text
//! shared out among the pieces cut from it.

use core::ops::Range;

use graphics::{Au, FontId, FontSize, GlyphId};
use unicode_segmentation::UnicodeSegmentation;

use super::piece::PieceGlyph;
use crate::domain::text::{ShapedGlyph, ShapedText};

/// The no-break space: spaced like a space, and never a place to break.
pub(super) const NO_BREAK_SPACE: char = '\u{a0}';

/// Invisible and without width until a line breaks at it.
pub(super) const SOFT_HYPHEN: char = '\u{ad}';

/// What a line broken at a soft hyphen ends in.
pub(super) const HYPHEN: &str = "-";

/// The used `letter-spacing` and `word-spacing` of one node.
#[derive(Clone, Copy)]
pub(super) struct Spacing {
    letter: Au,
    word: Au,
}

/// Shaped text once spaced: its glyphs, how far the pen went, and where each
/// grapheme cluster starts.
pub(super) struct Spaced {
    glyphs: Vec<PieceGlyph>,
    clusters: Vec<Edge>,
    end: Edge,
}

/// How far a [`Spaced`] text has got at the start of one of its clusters.
#[derive(Clone, Copy)]
struct Edge {
    byte: usize,
    pen: Au,
    glyphs: usize,
    no_break_spaces: i32,
}

/// The part of a [`Spaced`] text one piece draws, placed from its left edge.
#[derive(Default)]
pub(super) struct Slice {
    pub(super) glyphs: Vec<PieceGlyph>,
    pub(super) width: Au,
    pub(super) no_break_spaces: i32,
}

impl Spacing {
    pub(super) const fn new(letter: Au, word: Au) -> Self {
        Self { letter, word }
    }

    /// Places the glyphs of `shaped`, shaped from `text`. Half the letter
    /// spacing goes before each cluster and half after it, the odd `Au` after;
    /// word spacing follows each space and no-break space whole. `.notdef`
    /// moves the pen and is not placed.
    pub(super) fn place(self, text: &str, shaped: &ShapedText) -> Spaced {
        let before = Au::from_raw(self.letter.raw().div_euclid(2));
        let after = self.letter.saturating_sub(before);
        let mut starts = text.grapheme_indices(true).peekable();
        let mut spaced = Spaced {
            glyphs: Vec::new(),
            clusters: Vec::new(),
            end: Edge {
                byte: 0,
                pen: Au::ZERO,
                glyphs: 0,
                no_break_spaces: 0,
            },
        };
        let mut base = None;
        let glyphs = shaped.runs().flat_map(|run| {
            let face = (run.font(), run.size());
            run.glyphs().map(move |glyph| (face, glyph))
        });
        for (face, glyph) in glyphs {
            let source = glyph.source().start;
            if text
                .get(source..)
                .is_some_and(|rest| rest.starts_with(SOFT_HYPHEN))
            {
                continue;
            }
            if starts.peek().is_some_and(|(start, _)| *start <= source) {
                self.close(&mut spaced, after, base.take());
                while starts.peek().is_some_and(|(start, _)| *start <= source) {
                    base = starts
                        .next()
                        .and_then(|(_, cluster)| cluster.chars().next());
                }
                spaced.open(source);
                spaced.end.pen = spaced.end.pen.saturating_add(before);
            }
            spaced.push(face, glyph);
        }
        self.close(&mut spaced, after, base);
        spaced.end.byte = text.len();
        spaced
    }

    /// Ends the cluster that `base` began.
    fn close(self, spaced: &mut Spaced, after: Au, base: Option<char>) {
        let Some(base) = base else {
            return;
        };
        spaced.end.pen = spaced.end.pen.saturating_add(after);
        if !matches!(base, ' ' | NO_BREAK_SPACE) {
            return;
        }
        spaced.end.pen = spaced.end.pen.saturating_add(self.word);
        spaced.end.no_break_spaces = spaced
            .end
            .no_break_spaces
            .saturating_add(i32::from(base == NO_BREAK_SPACE));
    }
}

impl Spaced {
    fn open(&mut self, byte: usize) {
        self.clusters.push(Edge { byte, ..self.end });
    }

    fn push(&mut self, face: (FontId, FontSize), glyph: &ShapedGlyph) {
        if glyph.glyph() != GlyphId::NOTDEF {
            let gaps = self.end.no_break_spaces;
            let placed = PieceGlyph::new(face, glyph.glyph(), self.end.pen, gaps);
            self.glyphs.push(placed);
            self.end.glyphs = self.glyphs.len();
        }
        self.end.pen = self.end.pen.saturating_add(glyph.advance());
    }

    /// The edge of the first cluster starting at or after `byte`.
    fn edge_at(&self, byte: usize) -> Edge {
        let index = self.clusters.partition_point(|edge| edge.byte < byte);
        self.clusters.get(index).copied().unwrap_or(self.end)
    }

    /// Where each cluster starting in `bytes` ends, the last at `bytes.end`.
    pub(super) fn cluster_ends(&self, bytes: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let inner = self
            .clusters
            .partition_point(|edge| edge.byte <= bytes.start);
        self.clusters
            .iter()
            .skip(inner)
            .map(|edge| edge.byte)
            .take_while(move |byte| *byte < bytes.end)
            .chain([bytes.end])
    }

    /// How far the pen goes over the clusters starting in `bytes`.
    pub(super) fn width(&self, bytes: Range<usize>) -> Au {
        let start = self.edge_at(bytes.start);
        self.edge_at(bytes.end).pen.saturating_sub(start.pen)
    }

    /// What the clusters starting in `bytes` draw.
    pub(super) fn slice(&self, bytes: Range<usize>) -> Slice {
        let start = self.edge_at(bytes.start);
        let end = self.edge_at(bytes.end);
        let back = Au::ZERO.saturating_sub(start.pen);
        let glyphs = self
            .glyphs
            .get(start.glyphs..end.glyphs)
            .unwrap_or_default()
            .iter()
            .map(|glyph| glyph.rebased(back, start.no_break_spaces))
            .collect();
        Slice {
            glyphs,
            width: end.pen.saturating_sub(start.pen),
            no_break_spaces: end.no_break_spaces.saturating_sub(start.no_break_spaces),
        }
    }
}
