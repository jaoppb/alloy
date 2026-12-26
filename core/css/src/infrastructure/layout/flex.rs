//! Flexbox (CSS Flexbox L1 §9, v0.5 B4) — the formatting context a
//! `display: flex` container hands its in-flow children to.
//!
//! Every item is laid out through the [`driver`](super::driver) exactly like a
//! normal block child — a flex container never grows a second layout
//! algorithm, it only decides **what containing size** to
//! force on each child before asking for its box (CSS Flexbox L1 §9.2's
//! "used main size" and stretch's "used cross size" are both, mechanically,
//! just a forced content width or height).
//!
//! A naive stretch lays every item out twice, which is `2^n` layouts for `n`
//! nested containers (issue #165). So the second layout is skipped when it
//! could not differ from the first, and the first is remembered for the next
//! time an ancestor's stretch asks for it again.
//!
//! Contiguous text is one anonymous item (`flex_children.rs`, CSS Flexbox L1
//! §4). Items are sized by `flex/items.rs`: from their content when nothing
//! else says, and never flexed below their automatic minimum (§4.5).
//!
//! Two simplifications are declared here and belong as lines in
//! `core/css/tests/data/MANIFEST.md`, pre-approved by the v0.5 B4 handoff as an
//! explicit relief valve rather than a silent cut:
//!
//! 1. Wrapping (`flex-wrap: wrap` / `wrap-reverse`) only breaks lines when the
//!    main axis has a definite size to overflow against — an auto-sized
//!    `column` container (no declared/forced height) never wraps, since there
//!    is no limit to overflow. This is a single-line engine for that one case,
//!    not a general multi-line algorithm.
//! 2. `align-items: baseline` / `align-self: baseline` behave like
//!    `flex-start` — no first-baseline-of-line algorithm is implemented.

use graphics::{Au, Point};

use crate::application::ports::TextMeasurer;
use crate::domain::computed::display::Display;
use crate::domain::computed::flex::{
    AlignItems, FlexDirection, FlexStyle, FlexWrap, JustifyContent,
};
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::layout_box_tree::{BoxEdges, EdgeSizes};
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::box_model::BoxMetrics;
use crate::infrastructure::layout::context::{
    BlockInput, BlockResult, BorderBoxSize, ContainingBlock, ContentFlow, LayoutContext,
};
use crate::infrastructure::layout::driver::{Request, Step, has_percentage_offset};
use crate::infrastructure::layout::flex_children::flex_children;
use crate::infrastructure::layout::fragment::Fragments;
use crate::infrastructure::layout::inline::TextSequence;
use crate::infrastructure::layout::margin_collapse::{CollapsedMargin, MarginFlow};

mod free_space;
mod gaps;
mod items;

use free_space::{
    abstract_positions, distribute_align_content, justify_offsets, main_margins_of,
    mirror_main_origin, resolve_main_sizes,
};
use gaps::{Gaps, between};
use items::{ItemContent, ItemSizing, ResolvedItem, column_input};

/// A `display: flex` container laying its in-flow children out inside its
/// content box `inner` — also the containing block every item resolves
/// percentages against. First every item is sized ([`ItemSizing`]), then laid
/// out at its natural cross size ([`Measuring`]), then each is placed,
/// stretched ones possibly laid out again ([`Placing`]).
pub enum FlexFrame<'tree, M> {
    Empty,
    Sizing(Sizing<'tree, M>),
    Measuring(Box<Measuring<'tree, M>>),
    Placing(Placing<'tree, M>),
}

impl<'tree, M: TextMeasurer> FlexFrame<'tree, M> {
    pub fn open(
        context: &'tree LayoutContext<'tree, M>,
        node: &'tree StyledNode,
        inner: ContainingBlock,
        font_size: Au,
    ) -> Result<Self, CssError> {
        let style = node.style();
        let flex = style.flex();
        let axis = Axis::new(flex.direction());
        let (main_available, cross_available) = container_axes(axis, inner);

        let gaps = Gaps::of(
            style,
            context.fonts(font_size),
            axis.is_row(),
            Some(inner.width()),
            inner.height(),
        );

        let flex_ctx = FlexContext {
            gaps,
            context,
            font_size,
            inner,
            axis,
            justify: flex.justify_content(),
            align_items: flex.align_items(),
            main_available,
            text_align: style.text_align(),
        };

        let children = flex_children(context, node)?;
        if children.is_empty() {
            return Ok(Self::Empty);
        }

        Ok(Self::Sizing(Sizing {
            flex_ctx,
            flex,
            cross_available,
            items: ItemSizing::new(children),
        }))
    }

    pub fn resume(
        &mut self,
        mut answer: Option<BlockResult>,
    ) -> Result<Step<ContentFlow>, CssError> {
        loop {
            let next = match self {
                Self::Empty => return Ok(Step::Done(ContentFlow::empty())),
                Self::Placing(placing) => return placing.resume(answer),
                Self::Sizing(sizing) => {
                    match sizing.items.resume(sizing.flex_ctx, answer.take())? {
                        Step::Need(request) => return Ok(Step::Need(request)),
                        Step::Done(items) => Self::Measuring(Box::new(sizing.measuring(&items))),
                    }
                }
                Self::Measuring(measuring) => match measuring.resume(answer.take())? {
                    Step::Need(request) => return Ok(Step::Need(request)),
                    Step::Done(()) => Self::Placing(measuring.finish()),
                },
            };
            *self = next;
        }
    }
}

/// The items being sized, and what the next pass needs besides them.
pub struct Sizing<'tree, M> {
    flex_ctx: FlexContext<'tree, M>,
    flex: FlexStyle,
    cross_available: Option<Au>,
    items: ItemSizing,
}

impl<'tree, M> Sizing<'tree, M> {
    fn measuring(&self, items: &[ResolvedItem]) -> Measuring<'tree, M> {
        let lines = pack_lines(
            items,
            self.flex_ctx.main_available,
            self.flex.wrap(),
            self.flex_ctx.gaps.main,
        );
        Measuring {
            flex_ctx: self.flex_ctx,
            flex: self.flex,
            cross_available: self.cross_available,
            lines: lines.into_iter(),
            line: None,
            measured: Vec::new(),
        }
    }
}

/// The container's own main-axis and cross-axis available sizes: the main
/// axis of a `row` container and the cross axis of a `column` one are always
/// the definite content width this engine already resolved; the other axis
/// is definite only when a height was declared or forced (a flex item being
/// stretched by an ancestor flex container) — exactly the containing-block
/// height a box hands its content.
const fn container_axes(axis: Axis, inner: ContainingBlock) -> (Option<Au>, Option<Au>) {
    let width = Some(inner.width());
    if axis.is_row() {
        (width, inner.height())
    } else {
        (inner.height(), width)
    }
}

// ---- the direction abstraction --------------------------------------------

/// The one place `row` vs. `column` branches: everything else in this file
/// asks `Axis` which physical dimension is "main" and which is "cross".
#[derive(Clone, Copy)]
struct Axis {
    direction: FlexDirection,
}

impl Axis {
    const fn new(direction: FlexDirection) -> Self {
        Self { direction }
    }

    const fn is_row(self) -> bool {
        self.direction.is_horizontal()
    }

    const fn is_reversed(self) -> bool {
        self.direction.is_reversed()
    }

    const fn inner_main(self, metrics: BoxMetrics) -> Au {
        if self.is_row() {
            metrics.inner_horizontal()
        } else {
            metrics.inner_vertical()
        }
    }

    const fn inner_cross(self, metrics: BoxMetrics) -> Au {
        if self.is_row() {
            metrics.inner_vertical()
        } else {
            metrics.inner_horizontal()
        }
    }

    /// The margins before and after an item on the main axis, in abstract
    /// start-to-end order — a reversed axis starts from the other side.
    const fn main_margins(self, margin: EdgeSizes) -> (Au, Au) {
        let (first, last) = if self.is_row() {
            (margin.left(), margin.right())
        } else {
            (margin.top(), margin.bottom())
        };
        if self.is_reversed() {
            return (last, first);
        }
        (first, last)
    }

    /// Which of an item's main-axis margins are `auto`, in the order of
    /// [`Self::main_margins`].
    const fn auto_main_margins(self, metrics: BoxMetrics) -> (bool, bool) {
        let auto = metrics.auto_margins();
        let (first, last) = if self.is_row() {
            (auto.left(), auto.right())
        } else {
            (auto.top(), auto.bottom())
        };
        if self.is_reversed() {
            return (last, first);
        }
        (first, last)
    }

    /// Which of an item's cross-axis margins are `auto`, cross-start first.
    const fn auto_cross_margins(self, metrics: BoxMetrics) -> (bool, bool) {
        let auto = metrics.auto_margins();
        if self.is_row() {
            (auto.top(), auto.bottom())
        } else {
            (auto.left(), auto.right())
        }
    }

    const fn has_auto_cross_margin(self, metrics: BoxMetrics) -> bool {
        let (start, end) = self.auto_cross_margins(metrics);
        start || end
    }

    const fn margin_main(self, margin: EdgeSizes) -> Au {
        if self.is_row() {
            margin.horizontal()
        } else {
            margin.vertical()
        }
    }

    /// Overrides an item's main-axis containing size — the mechanism every
    /// flex item's used main size (post flex-basis/grow/shrink) is applied
    /// through, in place of whatever `width`/`height` it declared.
    const fn force_main(self, input: BlockInput, size: Au) -> BlockInput {
        if self.is_row() {
            input.with_forced_content_width(size)
        } else {
            input.with_forced_content_height(size)
        }
    }

    const fn outer_cross(self, result: &BlockResult) -> Au {
        if self.is_row() {
            result.outer_height()
        } else {
            result.outer_width()
        }
    }

    const fn point(self, main: Au, cross: Au) -> Point {
        if self.is_row() {
            Point::new(main, cross)
        } else {
            Point::new(cross, main)
        }
    }
}

/// Everything every step of this file reads and never mutates: the ambient
/// layout inputs plus the three container-level Flexbox properties that apply
/// to every item and every line alike.
struct FlexContext<'tree, M> {
    context: &'tree LayoutContext<'tree, M>,
    font_size: Au,
    inner: ContainingBlock,
    axis: Axis,
    justify: JustifyContent,
    align_items: AlignItems,
    main_available: Option<Au>,
    gaps: Gaps,
    /// The container's `text-align`, which its anonymous text items inherit.
    text_align: TextAlign,
}

impl<M> Clone for FlexContext<'_, M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M> Copy for FlexContext<'_, M> {}

/// A text item laid out at its used main size.
fn text_result<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    text: &TextSequence,
    item: &ResolvedItem,
    main_size: Au,
) -> Result<BlockResult, CssError> {
    let row = flex_ctx.axis.is_row();
    let width = if row {
        main_size
    } else {
        item.cross_width.unwrap_or_else(|| flex_ctx.inner.width())
    };
    let flow = text.lay_out(flex_ctx.context, width, flex_ctx.text_align)?;
    let height = if row { flow.height() } else { main_size };
    Ok(BlockResult::new(
        BorderBoxSize::new(width, height),
        BoxEdges::ZERO,
        (CollapsedMargin::ZERO, CollapsedMargin::ZERO),
        MarginFlow::Separated,
        flow.into_fragments(),
    ))
}

// ---- line packing (CSS Flexbox L1 §9.3) ------------------------------------

/// Greedily packs items into lines when wrapping is on **and** the main axis
/// has a definite size to overflow against (module doc, simplification 1);
/// otherwise every item shares one line.
fn pack_lines(
    items: &[ResolvedItem],
    main_available: Option<Au>,
    wrap: FlexWrap,
    gap: Au,
) -> Vec<Vec<ResolvedItem>> {
    let limit = main_available.filter(|_| wrap.wraps());
    let Some(limit) = limit else {
        return vec![items.to_vec()];
    };
    let mut lines: Vec<Vec<ResolvedItem>> = Vec::new();
    let mut current: Vec<ResolvedItem> = Vec::new();
    let mut current_main = Au::ZERO;
    for item in items {
        let added = current_main
            .saturating_add(gap)
            .saturating_add(item.outer_hypothetical());
        if !current.is_empty() && added > limit {
            lines.push(core::mem::take(&mut current));
            current_main = Au::ZERO;
        }
        if !current.is_empty() {
            current_main = current_main.saturating_add(gap);
        }
        current_main = current_main.saturating_add(item.outer_hypothetical());
        current.push(item.clone());
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

// ---- pass A: resolve each line's items and lay them out at their natural
// (unstretched) cross size, to learn every line's natural cross size --------

struct Entry {
    item: ResolvedItem,
    main_size: Au,
    border_main: Au,
    main_origin: Au,
    result: BlockResult,
}

struct LineLayout {
    entries: Vec<Entry>,
    cross_size: Au,
    main_extent: Au,
}

impl LineLayout {
    /// The main size the line's items and gaps take before any item flexes.
    fn hypothetical_extent(&self, gap: Au) -> Au {
        let gaps = between(gap, self.entries.len());
        self.entries.iter().fold(gaps, |sum, entry| {
            sum.saturating_add(entry.item.outer_hypothetical())
        })
    }
}

/// An item with its used main size and main-axis position, not yet laid out.
#[derive(Clone)]
struct Sized {
    item: ResolvedItem,
    main_size: Au,
    main_origin: Au,
    border_main: Au,
}

/// One line being measured.
struct LineRun {
    queued: std::vec::IntoIter<Sized>,
    asked: Option<Sized>,
    laid_out: LineLayout,
}

impl LineRun {
    fn new<M: TextMeasurer>(flex_ctx: FlexContext<'_, M>, line: &[ResolvedItem]) -> Self {
        let gap = flex_ctx.gaps.main;
        // The gaps are spoken for before the items flex into what is left.
        let available = flex_ctx
            .main_available
            .map(|size| size.saturating_sub(between(gap, line.len())));
        let (resolved_mains, leftover) = resolve_main_sizes(line, available);
        let (margins, leftover) = main_margins_of(line, flex_ctx.axis, leftover);
        let positions = abstract_positions(
            line,
            &resolved_mains,
            flex_ctx.axis,
            &margins,
            justify_offsets(flex_ctx.justify, leftover, line.len()),
            gap,
        );
        let sized: Vec<Sized> = line
            .iter()
            .cloned()
            .zip(resolved_mains)
            .zip(positions)
            .map(|((item, main_size), (main_origin, border_main))| Sized {
                item,
                main_size,
                main_origin,
                border_main,
            })
            .collect();
        Self {
            laid_out: LineLayout {
                entries: Vec::with_capacity(sized.len()),
                cross_size: Au::ZERO,
                main_extent: Au::ZERO,
            },
            queued: sized.into_iter(),
            asked: None,
        }
    }

    fn accept<M: TextMeasurer>(&mut self, flex_ctx: FlexContext<'_, M>, result: BlockResult) {
        if let Some(sized) = self.asked.take() {
            self.record(flex_ctx, sized, result);
        }
    }

    fn record<M: TextMeasurer>(
        &mut self,
        flex_ctx: FlexContext<'_, M>,
        sized: Sized,
        result: BlockResult,
    ) {
        let line = &mut self.laid_out;
        line.cross_size = line.cross_size.larger(flex_ctx.axis.outer_cross(&result));
        let (_, trailing) = flex_ctx
            .axis
            .main_margins(sized.item.metrics.edges().margin());
        line.main_extent = line.main_extent.larger(
            sized
                .main_origin
                .saturating_add(sized.border_main)
                .saturating_add(trailing),
        );
        line.entries.push(Entry {
            item: sized.item,
            main_size: sized.main_size,
            border_main: sized.border_main,
            main_origin: sized.main_origin,
            result,
        });
    }

    /// The next box the line needs laid out; a text item is laid out here, and
    /// a `column` item whose height flexing left alone is not laid out again.
    fn next_request<M: TextMeasurer>(
        &mut self,
        flex_ctx: FlexContext<'_, M>,
    ) -> Result<Option<Request>, CssError> {
        while let Some(mut sized) = self.queued.next() {
            let id = match &sized.item.content {
                ItemContent::Box(id) => *id,
                ItemContent::Text(text) => {
                    let result = text_result(flex_ctx, text, &sized.item, sized.main_size)?;
                    self.record(flex_ctx, sized, result);
                    continue;
                }
            };
            if let Some(result) = sized.item.measured.take() {
                let same_height = result.height() == sized.border_main;
                if same_height && !reads_definite_height(flex_ctx.context, id)? {
                    self.record(flex_ctx, sized, result);
                    continue;
                }
            }
            let input = if flex_ctx.axis.is_row() {
                BlockInput::new(flex_ctx.inner, flex_ctx.font_size)
            } else {
                column_input(flex_ctx, sized.item.cross_width)
            };
            let child_input = flex_ctx.axis.force_main(input, sized.main_size);
            self.asked = Some(sized);
            return Ok(Some(Request::Remembered(id, child_input)));
        }
        Ok(None)
    }

    fn finish<M: TextMeasurer>(self, flex_ctx: FlexContext<'_, M>) -> LineLayout {
        let mut line = self.laid_out;
        if !flex_ctx.axis.is_row() {
            line.cross_size = flex_ctx.inner.width();
        }
        line
    }
}

/// Pass A over every line.
pub struct Measuring<'tree, M> {
    flex_ctx: FlexContext<'tree, M>,
    flex: FlexStyle,
    cross_available: Option<Au>,
    lines: std::vec::IntoIter<Vec<ResolvedItem>>,
    line: Option<LineRun>,
    measured: Vec<LineLayout>,
}

impl<'tree, M: TextMeasurer> Measuring<'tree, M> {
    fn resume(&mut self, mut answer: Option<BlockResult>) -> Result<Step<()>, CssError> {
        let flex_ctx = self.flex_ctx;
        loop {
            if self.line.is_none() {
                let Some(line) = self.lines.next() else {
                    return Ok(Step::Done(()));
                };
                self.line = Some(LineRun::new(flex_ctx, &line));
            }
            if let Some(request) = self.advance(answer.take())? {
                return Ok(Step::Need(request));
            }
        }
    }

    /// Moves the current line along; `None` once it is fully measured.
    fn advance(&mut self, answer: Option<BlockResult>) -> Result<Option<Request>, CssError> {
        let flex_ctx = self.flex_ctx;
        let Some(line) = self.line.as_mut() else {
            return Ok(None);
        };
        if let Some(result) = answer {
            line.accept(flex_ctx, result);
        }
        if let Some(request) = line.next_request(flex_ctx)? {
            return Ok(Some(request));
        }
        if let Some(done) = self.line.take() {
            self.measured.push(done.finish(flex_ctx));
        }
        Ok(None)
    }

    /// The lines' cross sizes are known: distribute them over the container.
    fn finish(&mut self) -> Placing<'tree, M> {
        let flex_ctx = self.flex_ctx;
        let mut lines = core::mem::take(&mut self.measured);
        if self.flex.wrap().is_reversed() {
            lines.reverse();
        }

        let natural_cross: Vec<Au> = lines.iter().map(|line| line.cross_size).collect();
        let gap_total = between(flex_ctx.gaps.cross, lines.len());
        let natural_cross_total = natural_cross
            .iter()
            .fold(gap_total, |sum, size| sum.saturating_add(*size));
        let resolved_cross_total = self.cross_available.unwrap_or(natural_cross_total);
        // CSS Flexbox L1 §9.4: a single-line container's one line is always
        // exactly the container's own cross size — `align-content` only
        // redistributes leftover space when there are two or more lines.
        let (cross_start, cross_sizes, cross_gaps) = if lines.len() <= 1 {
            (Au::ZERO, vec![resolved_cross_total], Vec::new())
        } else {
            let (start, sizes, spaces) = distribute_align_content(
                self.flex.align_content(),
                resolved_cross_total.saturating_sub(gap_total),
                &natural_cross,
            );
            let gap = flex_ctx.gaps.cross;
            let spaces = spaces.iter().map(|space| space.saturating_add(gap));
            (start, sizes, spaces.collect())
        };
        let main_extent = flex_ctx.main_available.unwrap_or_else(|| {
            lines
                .iter()
                .fold(Au::ZERO, |acc, line| acc.larger(line.main_extent))
        });
        // A definite height replaces this; without one it is what the content
        // needs, which an outer flex container reads as this box's minimum.
        let content_height = if flex_ctx.axis.is_row() {
            natural_cross_total
        } else if flex_ctx.main_available.is_none() {
            main_extent
        } else {
            lines.iter().fold(Au::ZERO, |acc, line| {
                acc.larger(line.hypothetical_extent(flex_ctx.gaps.main))
            })
        };

        Placing {
            flex_ctx,
            lines: lines
                .into_iter()
                .zip(cross_sizes)
                .collect::<Vec<_>>()
                .into_iter(),
            gaps: cross_gaps.into_iter(),
            entries: Vec::new().into_iter(),
            cross_size: Au::ZERO,
            next_cross: cross_start,
            cross_start,
            main_extent,
            content_height,
            asked: None,
            fragments: Fragments::new(),
        }
    }
}

/// [`Fragments`] going into place line by line.
pub struct Placing<'tree, M> {
    flex_ctx: FlexContext<'tree, M>,
    lines: std::vec::IntoIter<(LineLayout, Au)>,
    gaps: std::vec::IntoIter<Au>,
    entries: std::vec::IntoIter<Entry>,
    /// The current line's cross size and origin, and the next line's origin.
    cross_size: Au,
    cross_start: Au,
    next_cross: Au,
    main_extent: Au,
    content_height: Au,
    /// Where the stretched item being laid out again will go.
    asked: Option<Point>,
    fragments: Fragments,
}

// ---- cross-axis placement: align-items / align-self (CSS Flexbox L1 §9.6) -

impl<M: TextMeasurer> Placing<'_, M> {
    fn resume(&mut self, answer: Option<BlockResult>) -> Result<Step<ContentFlow>, CssError> {
        if let (Some(point), Some(result)) = (self.asked.take(), answer) {
            self.put(result, point);
        }
        loop {
            let Some(entry) = self.entries.next() else {
                if self.next_line() {
                    continue;
                }
                let fragments = core::mem::take(&mut self.fragments);
                return Ok(Step::Done(ContentFlow::new(self.content_height, fragments)));
            };
            if let Some(request) = self.place(entry)? {
                return Ok(Step::Need(request));
            }
        }
    }

    fn next_line(&mut self) -> bool {
        let Some((line, cross_size)) = self.lines.next() else {
            return false;
        };
        self.cross_start = self.next_cross;
        self.cross_size = cross_size;
        self.entries = line.entries.into_iter();
        let gap = self.gaps.next().unwrap_or(Au::ZERO);
        self.next_cross = self
            .cross_start
            .saturating_add(cross_size)
            .saturating_add(gap);
        true
    }

    /// Puts one item in place, or asks for it stretched first.
    fn place(&mut self, entry: Entry) -> Result<Option<Request>, CssError> {
        let flex_ctx = self.flex_ctx;
        let axis = flex_ctx.axis;
        let effective_align = entry.item.flex.align_self().resolve(flex_ctx.align_items);
        let margin = entry.item.metrics.edges().margin();
        let leading_cross = if axis.is_row() {
            margin.top()
        } else {
            margin.left()
        };
        // Stretch only overrides an item's cross size when that item's own
        // cross-size property (`height`, on a row) is `auto` — an explicit
        // height wins over stretch (CSS Flexbox L1 §8.3).
        // A text item has no box of its own to stretch: its lines stay put.
        let stretched_box = match entry.item.content {
            ItemContent::Box(id)
                if axis.is_row()
                    && matches!(effective_align, AlignItems::Stretch)
                    && entry.item.metrics.height().is_none()
                    && !axis.has_auto_cross_margin(entry.item.metrics) =>
            {
                Some(id)
            }
            _ => None,
        };
        let main_origin =
            mirror_main_origin(axis, self.main_extent, entry.main_origin, entry.border_main);
        let offset = if stretched_box.is_some() {
            Au::ZERO
        } else {
            let free_cross = self
                .cross_size
                .saturating_sub(axis.outer_cross(&entry.result));
            if axis.has_auto_cross_margin(entry.item.metrics) {
                auto_margin_offset(axis.auto_cross_margins(entry.item.metrics), free_cross)
            } else {
                cross_offset(effective_align, free_cross)
            }
        };
        let cross_origin = self
            .cross_start
            .saturating_add(leading_cross)
            .saturating_add(offset);
        let point = axis.point(main_origin, cross_origin);
        if let Some(id) = stretched_box {
            return self.stretch(id, entry, point);
        }
        self.put(entry.result, point);
        Ok(None)
    }

    /// A `row` item stretched to its line's cross size: its first-pass result
    /// when that already is the answer, a second layout otherwise.
    fn stretch(
        &mut self,
        id: SnapshotId,
        entry: Entry,
        point: Point,
    ) -> Result<Option<Request>, CssError> {
        let flex_ctx = self.flex_ctx;
        let metrics = entry.item.metrics;
        let margin = metrics.edges().margin();
        let inner_cross = flex_ctx.axis.inner_cross(metrics);
        let target = metrics.limits().height.clamp(
            self.cross_size
                .saturating_sub(margin.vertical())
                .saturating_sub(inner_cross)
                .larger(Au::ZERO),
        );
        let same_height = entry.result.height() == target.saturating_add(inner_cross);
        if same_height && !reads_definite_height(flex_ctx.context, id)? {
            self.put(entry.result, point);
            return Ok(None);
        }
        let child_input = BlockInput::new(flex_ctx.inner, flex_ctx.font_size)
            .with_forced_content_width(entry.main_size)
            .with_forced_content_height(target);
        self.asked = Some(point);
        Ok(Some(Request::Remembered(id, child_input)))
    }

    fn put(&mut self, result: BlockResult, point: Point) {
        self.fragments.absorb(
            result
                .into_fragments()
                .translated(point.horizontal(), point.vertical()),
        );
    }
}

/// Whether making the item's height definite can change its layout even at the
/// same height: a `column` container then grows, shrinks and wraps its items
/// against it, and percentage offsets resolve against it.
fn reads_definite_height<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    id: SnapshotId,
) -> Result<bool, CssError> {
    let node = context.node(id)?;
    let style = node.style();
    let column = style.display() == Display::Flex && !Axis::new(style.flex().direction()).is_row();
    Ok(column || offsets_against(context, node)?)
}

/// Whether a box with `node`'s content box as its containing block has a
/// percentage offset — inline boxes pass that containing block on.
fn offsets_against<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Result<bool, CssError> {
    let mut pending: Vec<SnapshotId> = node.children().iter().collect();
    while let Some(id) = pending.pop() {
        let child = context.node(id)?;
        if has_percentage_offset(child.style()) {
            return Ok(true);
        }
        if child.style().display() == Display::Inline && !child.is_atomic_inline() {
            pending.extend(child.children().iter());
        }
    }
    Ok(false)
}

fn cross_offset(align: AlignItems, free_cross: Au) -> Au {
    match align {
        AlignItems::FlexEnd => free_cross,
        AlignItems::Center => halve(free_cross),
        AlignItems::FlexStart | AlignItems::Stretch | AlignItems::Baseline => Au::ZERO,
    }
}

/// Where `auto` cross margins put an item, which `align-self` then does not
/// (CSS Flexbox L1 §8.1); an item larger than its line stays at the start.
fn auto_margin_offset((start, end): (bool, bool), free_cross: Au) -> Au {
    let free = free_cross.larger(Au::ZERO);
    match (start, end) {
        (true, true) => halve(free),
        (true, false) => free,
        _ => Au::ZERO,
    }
}

fn halve(value: Au) -> Au {
    Au::from_raw(value.raw().checked_div(2).unwrap_or(0))
}
