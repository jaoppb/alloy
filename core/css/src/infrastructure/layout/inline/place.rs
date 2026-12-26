//! Alignment and placement: where each piece of each line box ends up.

use std::rc::Rc;

use graphics::{Au, Point, Rect};

use super::extent::Extent;
use super::fill::Line;
use super::piece::{Piece, PieceGlyph, PieceKind};
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::dom_snapshot::SnapshotId;
use crate::infrastructure::layout::fragment::rect_at;

/// Where every piece ended up, and how tall the whole run is.
pub(super) struct Placements {
    pub(super) height: Au,
    pub(super) pieces: Vec<Placed>,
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
}

impl Placements {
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
) -> Placements {
    let mut cursor = Au::ZERO;
    let mut pieces = Vec::new();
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
        cursor = cursor.saturating_add(extent.map_or(Au::ZERO, Extent::height));
    }
    Placements {
        height: cursor,
        pieces,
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
    let mut index = 0_usize;
    for piece in &line.pieces {
        let is_mark = piece.kind == PieceKind::Mark;
        let widened = widened_width(piece, extra, index);
        index = index.saturating_add(usize::from(!is_mark));
        let rect = piece_rect(piece, cursor, placement.band);
        placed.push(Placed {
            node: piece.node,
            rect,
            baseline: placement.band.baseline,
            line: line_index,
            text: piece.text.clone(),
            glyphs: piece.glyphs.clone(),
            is_mark,
        });
        cursor = cursor.saturating_add(widened);
    }
}

/// The piece's content area around the baseline, whatever the `line-height`:
/// what its backgrounds and link areas cover.
fn piece_rect(piece: &Piece, left: Au, band: Band) -> Rect {
    let metrics = piece.metrics;
    // A mark sits at its line's top, where a link to it should scroll.
    if piece.kind == PieceKind::Mark {
        return rect_at(Point::new(left, band.top), Au::ZERO, Au::ZERO);
    }
    let top = band.baseline.saturating_sub(metrics.ascent());
    rect_at(Point::new(left, top), metrics.width(), metrics.height())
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

/// A quantity split evenly over the gaps of one line, remainder first, so the
/// result is exact and deterministic.
#[derive(Clone, Copy)]
struct Extra {
    per_gap: i32,
    remainder: i32,
}

impl Extra {
    const NONE: Self = Self {
        per_gap: 0,
        remainder: 0,
    };

    fn spread(free: Au, gaps: usize) -> Self {
        let Ok(count) = i32::try_from(gaps) else {
            return Self::NONE;
        };
        if count == 0 {
            return Self::NONE;
        }
        let raw = free.raw();
        let per_gap = raw.checked_div(count).unwrap_or(0);
        let remainder = raw.checked_rem(count).unwrap_or(0);
        Self { per_gap, remainder }
    }

    /// The extra given to the gap at `index` among the ones already widened.
    fn share(self, widened: i32) -> Au {
        let bonus = i32::from(widened < self.remainder);
        Au::from_raw(self.per_gap.saturating_add(bonus))
    }
}

/// A gap's advance under justification is its own width plus its share; every
/// other piece advances by its own width.
fn widened_width(piece: &Piece, extra: Extra, index: usize) -> Au {
    let metrics = piece.metrics;
    if piece.kind != PieceKind::Space {
        return metrics.width();
    }
    let Ok(position) = i32::try_from(index) else {
        return metrics.width();
    };
    metrics.width().saturating_add(extra.share(position))
}
