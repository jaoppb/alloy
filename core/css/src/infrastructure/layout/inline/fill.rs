//! Line filling: measured pieces into line boxes, greedily.
//!
//! The pieces are first grouped into **units**, what may not be split at a
//! soft wrap opportunity; a unit goes on the line that has room for it. One
//! that no line has room for is split at its emergency breaks, if it has any,
//! and else overflows.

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

    fn push(&mut self, piece: Piece) {
        self.full_width = self.full_width.saturating_add(piece.metrics.width());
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

    /// How many places `text-align: justify` may widen on this line.
    pub(super) fn gap_count(&self) -> i32 {
        self.pieces
            .iter()
            .take(self.standing())
            .fold(0, |count, piece| count.saturating_add(piece.gaps))
    }
}

/// How many of `pieces` come before the spaces and marks that end them.
fn standing(pieces: &[Piece]) -> usize {
    let trailing = pieces
        .iter()
        .rev()
        .take_while(|piece| matches!(piece.kind, PieceKind::Space { .. } | PieceKind::Mark))
        .count();
    pieces.len().saturating_sub(trailing)
}

fn width_of(pieces: &[Piece]) -> Au {
    pieces.iter().fold(Au::ZERO, |width, piece| {
        width.saturating_add(piece.metrics.width())
    })
}

/// Greedy line breaking: a unit that does not fit opens a new line, and the
/// collapsible space that then ends or starts a line is dropped.
pub(super) fn fill_lines(pieces: &[Piece], limit: Au) -> Vec<Line> {
    let mut filler = LineFiller {
        lines: Vec::new(),
        current: Line::new(),
        limit,
    };
    let mut unit = Vec::new();
    // Marks wait for the piece that follows them, so each sits on its line.
    let mut marks = Vec::new();
    for piece in pieces {
        match piece.kind {
            PieceKind::Break => {
                filler.place(&mut unit);
                filler.force_break(piece.clone(), &mut marks);
            }
            PieceKind::Mark => marks.push(piece.clone()),
            _ => {
                if piece.join == Join::Soft {
                    filler.place(&mut unit);
                }
                unit.append(&mut marks);
                unit.push(piece.clone());
            }
        }
    }
    filler.place(&mut unit);
    filler.finish(marks)
}

struct LineFiller {
    lines: Vec<Line>,
    current: Line,
    limit: Au,
}

impl LineFiller {
    fn has_room_for(&self, unit: &[Piece]) -> bool {
        let standing = unit.get(..standing(unit)).unwrap_or_default();
        self.current.full_width.saturating_add(width_of(standing)) <= self.limit
    }

    /// Puts `unit` on the line that takes it, emptying it.
    fn place(&mut self, unit: &mut Vec<Piece>) {
        if unit.is_empty() {
            return;
        }
        if self.current.has_content() && !self.has_room_for(unit) {
            self.close();
        }
        let unit = core::mem::take(unit);
        if self.has_room_for(&unit) {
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
        if self.current.has_content() && !self.has_room_for(&part) {
            self.close();
        }
        self.push_all(part);
    }

    fn push_all(&mut self, pieces: Vec<Piece>) {
        for piece in pieces {
            let collapsible = piece.kind == PieceKind::Space { collapsible: true };
            if collapsible && !self.current.has_content() {
                continue;
            }
            self.current.push(piece);
        }
    }

    /// A `\n` or a `<br>` counts towards its line's height, and on an
    /// otherwise empty line it is what occupies it.
    fn force_break(&mut self, piece: Piece, marks: &mut Vec<Piece>) {
        self.trim();
        if self.current.has_content() {
            self.current.raise(piece.line);
        } else {
            self.current.push(piece);
        }
        for mark in marks.drain(..) {
            self.current.push(mark);
        }
        self.current.end = LineEnd::Forced;
        self.close();
    }

    /// Drops the collapsible spaces the current line ends in.
    fn trim(&mut self) {
        let pieces = &mut self.current.pieces;
        let kept = standing(pieces);
        let mut tail = pieces.split_off(kept);
        let before = tail.len();
        tail.retain(|piece| piece.kind != PieceKind::Space { collapsible: true });
        let trimmed = tail.len() != before;
        pieces.append(&mut tail);
        if trimmed {
            self.remeasure();
        }
    }

    fn remeasure(&mut self) {
        let pieces = core::mem::take(&mut self.current).pieces;
        for piece in pieces {
            self.current.push(piece);
        }
    }

    fn close(&mut self) {
        self.trim();
        let mut finished = core::mem::take(&mut self.current);
        let standing = finished.pieces.get(..finished.standing());
        finished.width = width_of(standing.unwrap_or_default());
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
