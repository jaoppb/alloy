//! Line filling: measured pieces into line boxes, greedily.

use graphics::Au;

use super::extent::Extent;
use super::piece::{Piece, PieceKind};

/// How a line box ended: where the filler wrapped, or at a mandatory break.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineEnd {
    /// The next piece did not fit, or the run ran out.
    Wrapped,
    /// A `\n` under `white-space: pre` or a `<br>` closed it.
    Forced,
}

/// One line box: the pieces on it, the extents that position them, and how it
/// ended.
pub(super) struct Line {
    pub(super) pieces: Vec<Piece>,
    pub(super) width: Au,
    /// What its pieces ask of its height; `None` while it holds only marks.
    pub(super) extent: Option<Extent>,
    end: LineEnd,
}

impl Line {
    const fn new() -> Self {
        Self {
            pieces: Vec::new(),
            width: Au::ZERO,
            extent: None,
            end: LineEnd::Wrapped,
        }
    }

    const fn end_at_forced_break(&mut self) {
        self.end = LineEnd::Forced;
    }

    /// Whether a mandatory break closed this line — such a line is never
    /// justified (CSS Text L3 §7.3).
    pub(super) fn ends_at_forced_break(&self) -> bool {
        self.end == LineEnd::Forced
    }

    fn push(&mut self, piece: Piece) {
        let metrics = piece.metrics;
        self.width = self.width.saturating_add(metrics.width());
        self.raise(piece.line);
        self.pieces.push(piece);
    }

    fn raise(&mut self, line: Option<Extent>) {
        self.extent = line.map(|line| line.holding(self.extent)).or(self.extent);
    }

    const fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// How many soft wrap opportunities sit between this line's words — the
    /// gaps `text-align: justify` widens.
    pub(super) fn gap_count(&self) -> usize {
        self.pieces
            .iter()
            .filter(|piece| piece.kind == PieceKind::Space)
            .count()
    }
}

/// Greedy line breaking: a word that does not fit opens a new line, and the
/// space that would have preceded it is dropped. A word wider than the whole
/// line overflows rather than being split — there is no hyphenation here.
pub(super) fn fill_lines(pieces: &[Piece], limit: Au) -> Vec<Line> {
    let mut filler = LineFiller::new(limit);
    for piece in pieces {
        filler.absorb(piece.clone());
    }
    filler.finish()
}

struct LineFiller {
    lines: Vec<Line>,
    current: Line,
    pending_space: Option<Piece>,
    /// Marks waiting for the piece that follows them, so each sits on its line.
    marks: Vec<Piece>,
    limit: Au,
}

impl LineFiller {
    const fn new(limit: Au) -> Self {
        Self {
            lines: Vec::new(),
            current: Line::new(),
            pending_space: None,
            marks: Vec::new(),
            limit,
        }
    }

    fn absorb(&mut self, piece: Piece) {
        match piece.kind {
            PieceKind::Break => self.force_break(piece),
            PieceKind::Space => self.hold_space(piece),
            PieceKind::Word | PieceKind::Atomic => self.place_word(piece),
            PieceKind::Mark => self.marks.push(piece),
        }
    }

    fn force_break(&mut self, piece: Piece) {
        self.pending_space = None;
        self.absorb_break(piece);
        self.flush_marks();
        self.current.end_at_forced_break();
        self.close();
    }

    /// A `\n` or a `<br>` counts towards its line's height, and on an
    /// otherwise empty line it is what occupies it.
    fn absorb_break(&mut self, piece: Piece) {
        if !self.current.is_empty() {
            return self.current.raise(piece.line);
        }
        self.current.push(piece);
    }

    fn hold_space(&mut self, piece: Piece) {
        if self.current.is_empty() {
            return;
        }
        self.pending_space = Some(piece);
    }

    fn place_word(&mut self, piece: Piece) {
        if self.overflows(&piece) {
            self.pending_space = None;
            self.close();
        }
        self.flush_pending_space();
        self.flush_marks();
        self.current.push(piece);
    }

    fn flush_marks(&mut self) {
        for mark in core::mem::take(&mut self.marks) {
            self.current.push(mark);
        }
    }

    /// Marks after the last content stay on its line; a run of marks alone
    /// makes one line with no height.
    fn flush_trailing_marks(&mut self) {
        if !self.current.is_empty() {
            return self.flush_marks();
        }
        let Some(last) = self.lines.last_mut() else {
            return self.flush_marks();
        };
        for mark in core::mem::take(&mut self.marks) {
            last.push(mark);
        }
    }

    fn overflows(&self, piece: &Piece) -> bool {
        if self.current.is_empty() || !piece.white_space.allows_soft_wrap() {
            return false;
        }
        let metrics = piece.metrics;
        let space = self.pending_width();
        let candidate = self
            .current
            .width
            .saturating_add(space)
            .saturating_add(metrics.width());
        candidate > self.limit
    }

    fn pending_width(&self) -> Au {
        self.pending_space
            .as_ref()
            .map_or(Au::ZERO, |space| space.metrics.width())
    }

    fn flush_pending_space(&mut self) {
        let Some(space) = self.pending_space.take() else {
            return;
        };
        self.current.push(space);
    }

    fn close(&mut self) {
        let finished = core::mem::replace(&mut self.current, Line::new());
        self.lines.push(finished);
    }

    fn finish(mut self) -> Vec<Line> {
        self.flush_trailing_marks();
        if !self.current.is_empty() {
            self.close();
        }
        self.lines
    }
}
