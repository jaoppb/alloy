//! Where a list marker goes (CSS Lists L3 §3, issue #71).
//!
//! An `inside` marker is ordinary inline content: its text is laid out like any
//! other, and its shape sits on the line as an atomic inline. An `outside`
//! marker takes no part in the flow: it is placed left of its item's content,
//! on the baseline of the item's first line.

use graphics::{Au, Point};

use super::context::{BlockInput, BlockResult, BorderBoxSize, ContainingBlock};
use super::fragment::{Fragment, Fragments, rect_at};
use super::inline;
use super::margin_collapse::{CollapsedMargin, MarginFlow};
use crate::application::ports::TextMeasurer;
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::computed::intrinsic::IntrinsicSize;
use crate::domain::dom_snapshot::{ChildIds, SnapshotId};
use crate::domain::error::CssError;
use crate::domain::layout_box_tree::{BoxEdges, EdgeSizes};
use crate::domain::list_marker::{MarkerKind, MarkerShape};
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::context::LayoutContext;

/// A shape's square, and where it sits against its baseline and the content.
#[derive(Clone, Copy)]
struct ShapeMetrics {
    side: Au,
    /// Between the baseline and the square's bottom edge.
    lift: Au,
    /// Between the square and the content after it.
    gap: Au,
}

impl ShapeMetrics {
    /// A bullet is three eighths of the font, a disclosure triangle half of
    /// it; both are centred about a quarter of it above the baseline.
    fn of(shape: MarkerShape, font_size: Au) -> Self {
        let fraction = |sixteenths: i32| {
            Au::from_raw(
                font_size
                    .raw()
                    .saturating_mul(sixteenths)
                    .saturating_div(16),
            )
        };
        let is_triangle = matches!(
            shape,
            MarkerShape::DisclosureClosed | MarkerShape::DisclosureOpen
        );
        let (side, above_baseline) = if is_triangle {
            (fraction(8), fraction(0))
        } else {
            (fraction(6), fraction(1))
        };
        Self {
            side,
            lift: above_baseline,
            gap: fraction(8),
        }
    }

    fn square(self, node: SnapshotId) -> Fragments {
        Fragments::one(Fragment::new(
            node,
            rect_at(Point::ORIGIN, self.side, self.side),
            BoxEdges::ZERO,
            IntrinsicSize::Resolved,
            ChildIds::new(),
        ))
    }
}

/// An `inside` shape as the atomic inline a line holds: its margins are the
/// gap after it and its height above the baseline.
pub fn shape_atom(node: SnapshotId, shape: MarkerShape, font_size: Au) -> BlockResult {
    let metrics = ShapeMetrics::of(shape, font_size);
    let margin = EdgeSizes::new(Au::ZERO, metrics.gap, metrics.lift, Au::ZERO);
    BlockResult::new(
        BorderBoxSize::new(metrics.side, metrics.side),
        BoxEdges::new(margin, EdgeSizes::ZERO, EdgeSizes::ZERO),
        (CollapsedMargin::ZERO, CollapsedMargin::ZERO),
        MarginFlow::Separated,
        metrics.square(node),
    )
}

/// An `outside` marker, placed from its item's content origin.
pub struct OutsideMarker {
    pub fragments: Fragments,
    /// The height of its line: what an item with no line of its own takes.
    pub height: Au,
}

/// The `outside` marker of `item`, on `baseline` — the item's first line's,
/// from the top of its content box — or at the top of an item with no line.
pub fn outside_marker<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    item: &StyledNode,
    font_size: Au,
    baseline: Option<Au>,
) -> Result<Option<OutsideMarker>, CssError> {
    let Some(marker) = outside_child(context, item)? else {
        return Ok(None);
    };
    match marker.marker() {
        Some(MarkerKind::Shape(shape)) => {
            shaped(context, marker.node(), shape, font_size, baseline).map(Some)
        }
        _ => written(context, marker.node(), font_size, baseline).map(Some),
    }
}

/// A marker is its item's first child.
fn outside_child<'tree, M: TextMeasurer>(
    context: &LayoutContext<'tree, M>,
    item: &StyledNode,
) -> Result<Option<&'tree StyledNode>, CssError> {
    let Some(first) = item.children().iter().next() else {
        return Ok(None);
    };
    let child = context.node(first)?;
    Ok(child.is_outside_marker().then_some(child))
}

fn shaped<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: SnapshotId,
    shape: MarkerShape,
    font_size: Au,
    baseline: Option<Au>,
) -> Result<OutsideMarker, CssError> {
    let line = inline::line_of(context, node, font_size)?;
    let metrics = ShapeMetrics::of(shape, font_size);
    let left = Au::ZERO.saturating_sub(metrics.side.saturating_add(metrics.gap));
    let top = baseline
        .unwrap_or(line.above)
        .saturating_sub(metrics.lift)
        .saturating_sub(metrics.side);
    Ok(OutsideMarker {
        fragments: metrics.square(node).translated(left, top),
        height: line.height,
    })
}

/// The marker's text on one line as wide as it is, ending at the content edge.
fn written<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: SnapshotId,
    font_size: Au,
    baseline: Option<Au>,
) -> Result<OutsideMarker, CssError> {
    let width = inline::own_text_widths(context, node, font_size)?.max;
    let input = BlockInput::new(ContainingBlock::new(width, None), font_size);
    let flow = inline::layout_own_text(context, node, input, TextAlign::Left)?;
    let own = flow.first_baseline().unwrap_or(Au::ZERO);
    let top = baseline.map_or(Au::ZERO, |baseline| baseline.saturating_sub(own));
    let height = flow.height();
    let left = Au::ZERO.saturating_sub(width);
    Ok(OutsideMarker {
        fragments: flow.into_fragments().translated(left, top),
        height,
    })
}
