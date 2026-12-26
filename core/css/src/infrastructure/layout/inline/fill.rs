//! Line filling: measured pieces into line boxes, greedily.
//!
//! The pieces are first grouped into **units**, what may not be split at a
//! soft wrap opportunity; a unit goes on the line that has room for it. One
//! that no line has room for is split at its emergency breaks, if it has any,
//! and else overflows.

use core::ops::Range;

use graphics::Au;

use super::breaking::Join;
use super::extent::Extent;
use super::piece::{Piece, PieceKind};

/// How a line box ended: where the filler wrapped, or at a mandatory break.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineEnd {
    /// The next piece did not fit, or the run ran out.
    Wrapped,
    /// A preserved `\n` or a `<br>` closed it.
    Forced,
}

/// One line box: the pieces on it, the extents that position them, and how it
/// ended.
pub(super) struct Line {
    pub(super) pieces: Vec<Piece>,
    /// How wide what alignment and justification see is: the line without the
    /// preserved spaces that hang at its end.
    pub(super) width: Au,
    /// How wide every piece is, those spaces included.
    pub(super) full_width: Au,
    /// What its pieces ask of its height; `None` while it holds only marks.
    pub(super) extent: Option<Extent>,
    end: LineEnd,
}

impl Line {
    const fn new() -> Self {
        Self {
            pieces: Vec::new(),
            width: Au::ZERO,
            full_width: Au::ZERO,
            extent: None,
            end: LineEnd::Wrapped,
        }
    }

    /// Whether a mandatory break closed this line — such a line is never
    /// justified (CSS Text L3 §7.3).
    pub(super) fn ends_at_forced_break(&self) -> bool {
        self.end == LineEnd::Forced
    }

    fn push(&mut self, mut piece: Piece) {
        let width = piece.width_from(self.full_width);
        piece.metrics = piece.metrics.with_width(width);
        self.full_width = self.full_width.saturating_add(width);
        self.raise(piece.line);
        self.pieces.push(piece);
    }

    fn raise(&mut self, line: Option<Extent>) {
        self.extent = line.map(|line| line.holding(self.extent)).or(self.extent);
    }

    /// Whether anything but marks is on the line.
    fn has_content(&self) -> bool {
        self.pieces
            .iter()
            .any(|piece| piece.kind != PieceKind::Mark)
    }

    /// How many pieces the line holds up to its hanging spaces.
    pub(super) fn standing(&self) -> usize {
        standing(&self.pieces)
    }

    /// The pieces justification may widen: those past the last tab, whose
    /// stop must not move, and before the white space that trails.
    pub(super) fn justifiable(&self) -> Range<usize> {
        let end = self.standing();
        let tabbed = self
            .pieces
            .iter()
            .take(end)
            .rposition(|piece| matches!(piece.kind, PieceKind::Tab { .. }));
        tabbed.map_or(0, |tab| tab.saturating_add(1))..end
    }

    /// How many places `text-align: justify` may widen on this line.
    pub(super) fn gap_count(&self) -> i32 {
        let range = self.justifiable();
        self.pieces
            .get(range)
            .unwrap_or_default()
            .iter()
            .fold(0, |count, piece| count.saturating_add(piece.gaps))
    }

    /// Shows the hyphen of a line broken at a soft one.
    fn hyphenate(&mut self) {
        let last = self
            .pieces
            .iter_mut()
            .rev()
            .find(|piece| piece.kind != PieceKind::Mark);
        let Some(last) = last.filter(|piece| piece.hyphen.is_some()) else {
            return;
        };
        *last = last.hyphenated();
        self.remeasure();
    }

    fn remeasure(&mut self) {
        let pieces = core::mem::take(&mut self.pieces);
        self.full_width = Au::ZERO;
        self.extent = None;
        for piece in pieces {
            self.push(piece);
        }
    }
}

/// How many of `pieces` come before the white space and marks that trail them.
fn standing(pieces: &[Piece]) -> usize {
    let trailing = pieces
        .iter()
        .rev()
        .take_while(|piece| piece.may_trail())
        .count();
    pieces.len().saturating_sub(trailing)
}

/// Where the pen is after `pieces`, from `pen`.
fn advance(pen: Au, pieces: &[Piece]) -> Au {
    pieces
        .iter()
        .fold(pen, |pen, piece| pen.saturating_add(piece.width_from(pen)))
}

/// Where the pen is after what of `unit` stands on a line, from `pen`.
fn advance_standing(pen: Au, unit: &[Piece]) -> Au {
    advance(pen, unit.get(..standing(unit)).unwrap_or_default())
}

/// The width of the hyphen `unit` shows if a line breaks after it.
fn hyphen_of(unit: &[Piece]) -> Option<Au> {
    let last = unit
        .iter()
        .rev()
        .find(|piece| piece.kind != PieceKind::Mark);
    last.and_then(|piece| piece.hyphen.as_ref())
        .map(|hyphen| hyphen.width)
}

/// What a line takes or leaves as one: a unit of pieces, or a forced break
/// with the marks before it.
enum Block {
    Unit(Vec<Piece>),
    Break(Piece, Vec<Piece>),
}

/// The pieces cut at the soft wrap opportunities and forced breaks, and the
/// marks after the last of them.
fn blocks_of(pieces: &[Piece]) -> (Vec<Block>, Vec<Piece>) {
    let mut blocks = Vec::new();
    let mut unit: Vec<Piece> = Vec::new();
    // Marks wait for the piece that follows them, so each sits on its line.
    let mut marks = Vec::new();
    for piece in pieces {
        match piece.kind {
            PieceKind::Break => {
                close_unit(&mut blocks, &mut unit);
                blocks.push(Block::Break(piece.clone(), core::mem::take(&mut marks)));
            }
            PieceKind::Mark => marks.push(piece.clone()),
            _ => {
                if piece.join == Join::Soft {
                    close_unit(&mut blocks, &mut unit);
                }
                unit.append(&mut marks);
                unit.push(piece.clone());
            }
        }
    }
    close_unit(&mut blocks, &mut unit);
    (blocks, marks)
}

fn close_unit(blocks: &mut Vec<Block>, unit: &mut Vec<Piece>) {
    if !unit.is_empty() {
        blocks.push(Block::Unit(core::mem::take(unit)));
    }
}

/// Greedy line breaking: a unit that does not fit opens a new line, and the
/// collapsible space that then ends or starts a line is dropped.
pub(super) fn fill_lines(pieces: &[Piece], limit: Au) -> Vec<Line> {
    let mut filler = LineFiller {
        lines: Vec::new(),
        current: Line::new(),
        limit,
    };
    let (mut blocks, marks) = blocks_of(pieces);
    let mut rest = blocks.as_mut_slice();
    while let Some((block, after)) = rest.split_first_mut() {
        match block {
            Block::Unit(unit) => filler.place(core::mem::take(unit), after),
            Block::Break(piece, marks) => {
                filler.force_break(piece.clone(), core::mem::take(marks));
            }
        }
        rest = after;
    }
    filler.finish(marks)
}

struct LineFiller {
    lines: Vec<Line>,
    current: Line,
    limit: Au,
}

impl LineFiller {
    /// Whether the current line takes `unit`, which `after` follows. A unit
    /// ending in a soft hyphen leaves room for the hyphen, unless all the
    /// word's further stretches fit too.
    fn has_room_for(&self, unit: &[Piece], after: &[Block]) -> bool {
        let pen = self.current.full_width;
        let end = advance_standing(pen, unit);
        if end > self.limit {
            return false;
        }
        let Some(hyphen) = hyphen_of(unit) else {
            return true;
        };
        end.saturating_add(hyphen) <= self.limit || self.takes_rest(advance(pen, unit), after)
    }

    /// Whether the units up to the first that ends in no soft hyphen all fit
    /// from `pen`.
    fn takes_rest(&self, mut pen: Au, after: &[Block]) -> bool {
        for block in after {
            let Block::Unit(unit) = block else {
                return true;
            };
            if advance_standing(pen, unit) > self.limit {
                return false;
            }
            if hyphen_of(unit).is_none() {
                return true;
            }
            pen = advance(pen, unit);
        }
        true
    }

    /// Puts `unit` on the line that takes it.
    fn place(&mut self, unit: Vec<Piece>, after: &[Block]) {
        if self.current.has_content() && !self.has_room_for(&unit, after) {
            self.wrap();
        }
        if self.has_room_for(&unit, after) {
            return self.push_all(unit);
        }
        let mut part = Vec::new();
        for piece in unit {
            if matches!(piece.join, Join::Emergency { .. }) {
                self.place_part(core::mem::take(&mut part));
            }
            part.push(piece);
        }
        self.place_part(part);
    }

    /// One stretch between two emergency breaks: each line takes at least one.
    fn place_part(&mut self, part: Vec<Piece>) {
        if self.current.has_content() && !self.has_room_for(&part, &[]) {
            self.wrap();
        }
        self.push_all(part);
    }

    fn push_all(&mut self, pieces: Vec<Piece>) {
        for piece in pieces {
            if piece.is_trimmed_space() && !self.current.has_content() {
                continue;
            }
            self.current.push(piece);
        }
    }

    /// A `\n` or a `<br>` counts towards its line's height, and on an
    /// otherwise empty line it is what occupies it.
    fn force_break(&mut self, piece: Piece, marks: Vec<Piece>) {
        self.trim();
        if self.current.has_content() {
            self.current.raise(piece.line);
        } else {
            self.current.push(piece);
        }
        for mark in marks {
            self.current.push(mark);
        }
        self.current.end = LineEnd::Forced;
        self.close();
    }

    /// Drops the collapsible spaces the current line ends in.
    fn trim(&mut self) {
        let kept = self.current.standing();
        let mut tail = self.current.pieces.split_off(kept);
        let before = tail.len();
        tail.retain(|piece| !piece.is_trimmed_space());
        let trimmed = tail.len() != before;
        self.current.pieces.append(&mut tail);
        if trimmed {
            self.current.remeasure();
        }
    }

    /// Closes a line the next content does not fit on.
    fn wrap(&mut self) {
        self.trim();
        self.current.hyphenate();
        self.close();
    }

    fn close(&mut self) {
        self.trim();
        let mut finished = core::mem::take(&mut self.current);
        let standing = finished.pieces.get(..finished.standing());
        finished.width = advance(Au::ZERO, standing.unwrap_or_default());
        self.lines.push(finished);
    }

    /// Marks after the last content stay on its line; a run of marks alone
    /// makes one line with no height.
    fn finish(mut self, marks: Vec<Piece>) -> Vec<Line> {
        if !self.current.has_content() && !self.current.pieces.is_empty() {
            self.current = Line::new();
        }
        let target = if self.current.has_content() || self.lines.is_empty() {
            &mut self.current
        } else {
            self.lines.last_mut().unwrap_or(&mut self.current)
        };
        for mark in marks {
            target.push(mark);
        }
        if !self.current.pieces.is_empty() {
            self.close();
        }
        self.lines
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}
