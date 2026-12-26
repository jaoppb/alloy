//! [`Spacing`] — `letter-spacing` and `word-spacing` added to the natural
//! advances of shaped text, giving each glyph its place in its piece.

use graphics::{Au, FontId, FontSize, GlyphId};

use super::cluster::extends_cluster;
use super::piece::PieceGlyph;
use crate::domain::text::{ShapedGlyph, ShapedText};

/// The no-break space: spaced like a space, and never a place to break.
pub(super) const NO_BREAK_SPACE: char = '\u{a0}';

/// The used `letter-spacing` and `word-spacing` of one node.
#[derive(Clone, Copy)]
pub(super) struct Spacing {
    letter: Au,
    word: Au,
}

/// Shaped text once spaced: its glyphs, how far the pen went, and how many
/// no-break spaces justification may widen.
pub(super) struct Spaced {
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
        let mut spaced = Spaced {
            glyphs: Vec::new(),
            width: Au::ZERO,
            no_break_spaces: 0,
        };
        let mut glyphs = shaped
            .runs()
            .flat_map(|run| {
                let face = (run.font(), run.size());
                run.glyphs().map(move |glyph| (face, glyph))
            })
            .peekable();
        let mut base = None;
        while let Some((face, glyph)) = glyphs.next() {
            let character = first_character(text, glyph);
            if base.is_none() {
                base = Some(character);
                spaced.width = spaced.width.saturating_add(before);
            }
            spaced.push(face, glyph);
            let continues = glyphs
                .peek()
                .is_some_and(|(_, next)| extends_cluster(character, first_character(text, next)));
            if !continues {
                self.close(&mut spaced, after, base.take());
            }
        }
        spaced
    }

    /// Ends the cluster that `base` began.
    fn close(self, spaced: &mut Spaced, after: Au, base: Option<char>) {
        spaced.width = spaced.width.saturating_add(after);
        let Some(base @ (' ' | NO_BREAK_SPACE)) = base else {
            return;
        };
        spaced.width = spaced.width.saturating_add(self.word);
        spaced.no_break_spaces = spaced
            .no_break_spaces
            .saturating_add(i32::from(base == NO_BREAK_SPACE));
    }
}

impl Spaced {
    fn push(&mut self, face: (FontId, FontSize), glyph: &ShapedGlyph) {
        if glyph.glyph() != GlyphId::NOTDEF {
            let placed = PieceGlyph::new(face, glyph.glyph(), self.width, self.no_break_spaces);
            self.glyphs.push(placed);
        }
        self.width = self.width.saturating_add(glyph.advance());
    }
}

fn first_character(text: &str, glyph: &ShapedGlyph) -> char {
    text.get(glyph.source())
        .and_then(|source| source.chars().next())
        .unwrap_or_default()
}
