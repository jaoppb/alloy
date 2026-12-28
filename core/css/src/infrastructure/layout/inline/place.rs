//! Alignment and placement: where each piece of each line box ends up.

use std::rc::Rc;

use graphics::{Au, Point, Rect};

use super::ellipsis::Ellipsis;
use super::extent::Extent;
use super::fill::Line;
use super::justify::Extra;
use super::piece::{Piece, PieceGlyph, PieceKind};
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::dom_snapshot::SnapshotId;
use crate::infrastructure::layout::fragment::rect_at;

/// Where every piece ended up, and how tall the whole run is.
pub(super) struct Placements {
    pub(super) height: Au,
    pub(super) pieces: Vec<Placed>,
    /// The ellipsis of each line cut short, which is its container's.
    pub(super) ellipses: Vec<Placed>,
}

/// One piece on its line: whose it is, where it sits, which line box holds it
/// (0-based), and the text it draws.
pub(super) struct Placed {
    pub(super) node: SnapshotId,
    pub(super) rect: Rect,
    pub(super) baseline: Au,
    pub(super) line: usize,
    pub(super) text: Option<Rc<str>>,
    pub(super) glyphs: Rc<[PieceGlyph]>,
    pub(super) is_mark: bool,
    /// Whether an ellipsis removed it.
    pub(super) is_removed: bool,
}

impl Placements {
    /// The baseline of the first line holding anything but marks.
    pub(super) fn first_baseline(&self) -> Option<Au> {
        self.pieces
            .iter()
            .find(|placed| !placed.is_mark)
            .map(|placed| placed.baseline)
    }

    pub(super) fn holds_marks_only(&self) -> bool {
        !self.pieces.is_empty() && self.pieces.iter().all(|placed| placed.is_mark)
    }
}

/// Stacks `lines`, each as tall as its pieces and the block container's
/// `strut` ask (CSS 2.1 §10.8.1). A line of marks alone has no height.
pub(super) fn place(
    lines: &[Line],
    content_width: Au,
    align: TextAlign,
    strut: Option<Extent>,
    ellipsis: Option<&Ellipsis>,
) -> Placements {
    let mut cursor = Au::ZERO;
    let mut pieces = Vec::new();
    let mut cut_ends = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let last = index.saturating_add(1) == lines.len();
        let extent = line.extent.map(|extent| extent.holding(strut));
        let baseline = cursor.saturating_add(extent.map_or(Au::ZERO, Extent::above));
        place_line(
            line,
            LinePlacement::new(content_width, align, Band::new(cursor, baseline), last),
            index,
            &mut pieces,
        );
        let cut = ellipsis.zip(line.ellipsis);
        cut_ends.extend(cut.map(|(ellipsis, at)| ellipsis.placed(at, baseline, index)));
        cursor = cursor.saturating_add(extent.map_or(Au::ZERO, Extent::height));
    }
    Placements {
        height: cursor,
        pieces,
        ellipses: cut_ends,
    }
}

impl Ellipsis {
    /// This ellipsis starting `left` along line number `line`.
    fn placed(&self, left: Au, baseline: Au, line: usize) -> Placed {
        let piece = self.piece();
        let band = Band::new(baseline, baseline);
        Placed {
            node: piece.node,
            rect: piece_rect(piece, left, piece.metrics.width(), band),
            baseline,
            line,
            text: piece.text.clone(),
            glyphs: Rc::clone(&piece.glyphs),
            is_mark: false,
            is_removed: false,
        }
    }
}

/// A line box's top and baseline, down the block.
#[derive(Clone, Copy)]
struct Band {
    top: Au,
    baseline: Au,
}

impl Band {
    const fn new(top: Au, baseline: Au) -> Self {
        Self { top, baseline }
    }
}

/// Everything one line needs to know about where it sits and how it aligns.
#[derive(Clone, Copy)]
struct LinePlacement {
    content_width: Au,
    align: TextAlign,
    band: Band,
    is_last: bool,
}

impl LinePlacement {
    const fn new(content_width: Au, align: TextAlign, band: Band, is_last: bool) -> Self {
        Self {
            content_width,
            align,
            band,
            is_last,
        }
    }
}

fn place_line(line: &Line, placement: LinePlacement, line_index: usize, placed: &mut Vec<Placed>) {
    let mut cursor = start_offset(line, placement);
    let extra = justification(line, placement);
    let mut gaps = 0;
    let justifiable = line.justifiable();
    for (index, piece) in line.pieces.iter().enumerate() {
        let share = if justifiable.contains(&index) {
            piece.gaps
        } else {
            0
        };
        let width = piece
            .metrics
            .width()
            .saturating_add(extra.over(gaps, share));
        let rect = piece_rect(piece, cursor, width, placement.band);
        placed.push(Placed {
            node: piece.node,
            rect,
            baseline: placement.band.baseline,
            line: line_index,
            text: piece.text.clone(),
            glyphs: widened(&piece.glyphs, extra, gaps),
            is_mark: matches!(piece.kind, PieceKind::Mark | PieceKind::Removed { .. }),
            is_removed: matches!(piece.kind, PieceKind::Removed { .. }),
        });
        gaps = gaps.saturating_add(share);
        cursor = cursor.saturating_add(width);
    }
}

/// `glyphs` moved past the no-break spaces before each of them, which grew;
/// `first` is the line's number of the piece's first gap.
fn widened(glyphs: &Rc<[PieceGlyph]>, extra: Extra, first: i32) -> Rc<[PieceGlyph]> {
    if glyphs.iter().all(|glyph| glyph.gaps_before() == 0) {
        return Rc::clone(glyphs);
    }
    glyphs
        .iter()
        .map(|glyph| glyph.shifted(extra.over(first, glyph.gaps_before())))
        .collect()
}

/// The piece's content area around the baseline, whatever the `line-height`:
/// what its backgrounds and link areas cover.
fn piece_rect(piece: &Piece, left: Au, width: Au, band: Band) -> Rect {
    let metrics = piece.metrics;
    // A mark sits at its line's top, where a link to it should scroll.
    let mark = |at| rect_at(Point::new(at, band.top), Au::ZERO, Au::ZERO);
    match piece.kind {
        PieceKind::Mark => return mark(left),
        PieceKind::Removed { at } => return mark(at),
        _ => {}
    }
    let top = band.baseline.saturating_sub(metrics.ascent());
    rect_at(Point::new(left, top), width, metrics.height())
}

/// The `text-align` offset of a line's first piece. `justify` starts flush
/// left and widens the gaps instead.
const fn start_offset(line: &Line, placement: LinePlacement) -> Au {
    let free = placement.content_width.saturating_sub(line.width);
    if free.is_negative() {
        return Au::ZERO;
    }
    match placement.align {
        TextAlign::Left | TextAlign::Justify => Au::ZERO,
        TextAlign::Right => free,
        TextAlign::Center => half(free),
    }
}

const fn half(value: Au) -> Au {
    Au::from_raw(value.raw() / 2)
}

/// How much every inter-word gap grows under `text-align: justify`. The last
/// line of a block and a line a forced break ends are never justified: the
/// initial `text-align-last: auto` starts them (CSS Text L3 §7.3).
fn justification(line: &Line, placement: LinePlacement) -> Extra {
    if placement.align != TextAlign::Justify || placement.is_last || line.ends_at_forced_break() {
        return Extra::NONE;
    }
    let free = placement.content_width.saturating_sub(line.width);
    if free.is_negative() || free.is_zero() {
        return Extra::NONE;
    }
    Extra::spread(free, line.gap_count())
}
