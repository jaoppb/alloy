//! `text-overflow: ellipsis` (CSS Overflow L3 §4, issue #57): every line too
//! wide for its block container loses grapheme clusters and atomic inlines
//! from its end until an ellipsis fits after what is left.
//!
//! It acts on filled lines, so it changes no line's size and no min-content or
//! max-content width, and a cut line, still too wide to its alignment, stays
//! where it started.

use graphics::Au;

use super::fill::Line;
use super::piece::Piece;
use super::segment::Setting;
use crate::application::ports::TextMeasurer;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::infrastructure::layout::block::cuts_inline_overflow;
use crate::infrastructure::layout::context::LayoutContext;

/// The ellipsis of one block container, set in its own font.
pub(super) struct Ellipsis {
    piece: Piece,
}

impl Ellipsis {
    /// What `container` cuts its lines with, `None` when it only clips them.
    pub(super) fn of<M: TextMeasurer>(
        context: &LayoutContext<'_, M>,
        container: SnapshotId,
        font_size: Au,
    ) -> Result<Option<Self>, CssError> {
        let styled = context.node(container)?;
        let style = styled.style();
        let Some(parent) = styled.parent() else {
            return Ok(None);
        };
        let asked = style.text_advance().text_overflow().is_ellipsis();
        if !asked || !cuts_inline_overflow(styled, context.node(parent)?) {
            return Ok(None);
        }
        let setting = Setting::of(context, style, font_size, None);
        let piece = setting.ellipsis(context, container)?;
        Ok(Some(Self { piece }))
    }

    pub(super) const fn piece(&self) -> &Piece {
        &self.piece
    }

    /// Cuts the lines of `lines` that pass `limit`.
    pub(super) fn cut(&self, lines: &mut [Line], limit: Au) {
        let room = limit.saturating_sub(self.piece.metrics.width());
        for line in lines.iter_mut().filter(|line| line.width > limit) {
            cut_line(line, room);
        }
    }
}

/// Where a line ends once cut: in the piece numbered `piece`, after `length`
/// bytes of its text or all of it, `end` along the line.
#[derive(Clone, Copy)]
struct Cut {
    piece: usize,
    length: Option<usize>,
    end: Au,
}

/// Every place `pieces` may end, from the line's start on.
fn cuts(pieces: &[Piece]) -> impl Iterator<Item = Cut> + '_ {
    let starts = pieces.iter().scan(Au::ZERO, |pen, piece| {
        let start = *pen;
        *pen = pen.saturating_add(piece.metrics.width());
        Some((start, piece))
    });
    starts
        .enumerate()
        .filter(|(_, (_, piece))| piece.is_content())
        .flat_map(|(index, (start, piece))| cuts_in(index, start, piece))
}

fn cuts_in(index: usize, start: Au, piece: &Piece) -> impl Iterator<Item = Cut> + '_ {
    let cut = move |length, width| Cut {
        piece: index,
        length,
        end: start.saturating_add(width),
    };
    let mut clusters = piece
        .cluster_cuts()
        .map(move |(length, width)| cut(Some(length), width))
        .peekable();
    let whole = clusters
        .peek()
        .is_none()
        .then(|| cut(None, piece.metrics.width()));
    clusters.chain(whole)
}

/// Keeps what ends within `room`, and always the first cluster or atomic
/// inline; the rest becomes marks where it was.
fn cut_line(line: &mut Line, room: Au) {
    let last = cuts(&line.pieces).reduce(|first, next| if next.end <= room { next } else { first });
    let Some(last) = last else {
        return;
    };
    let mut pen = Au::ZERO;
    for (index, piece) in line.pieces.iter_mut().enumerate() {
        let start = pen;
        pen = pen.saturating_add(piece.metrics.width());
        if index > last.piece {
            *piece = piece.removed(start);
        }
        if index == last.piece {
            *piece = last
                .length
                .map_or_else(|| piece.clone(), |length| piece.cut_to(length));
        }
    }
    line.ellipsis = Some(last.end);
}
