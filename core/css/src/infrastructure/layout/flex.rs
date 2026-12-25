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

use graphics::{Au, Point, Px};

use crate::application::ports::TextMeasurer;
use crate::domain::computed::display::Display;
use crate::domain::computed::flex::{
    AlignContent, AlignItems, FlexDirection, FlexFactor, FlexStyle, FlexWrap, JustifyContent,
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

mod gaps;
mod items;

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

// ---- main-axis distribution: flex-grow / flex-shrink (CSS Flexbox L1 §9.7) -

/// Resolves every item's used main size, and reports the main-axis space
/// `justify-content` still has to place. Every round distributes the free space
/// over the items still flexing, then freezes those that break their bounds in
/// the direction of the total violation (CSS Flexbox L1 §9.7).
fn resolve_main_sizes(line: &[ResolvedItem], main_available: Option<Au>) -> (Vec<Au>, Au) {
    let Some(available) = main_available else {
        let sizes = line.iter().map(ResolvedItem::hypothetical);
        return (sizes.collect(), Au::ZERO);
    };
    let used = line.iter().fold(Au::ZERO, |sum, item| {
        sum.saturating_add(item.outer_hypothetical())
    });
    let flexing = if used < available {
        Flexing::Grow
    } else {
        Flexing::Shrink
    };
    let mut frozen: Vec<Option<Au>> = line.iter().map(|item| flexing.inflexible(item)).collect();
    while frozen.iter().any(Option::is_none) {
        freeze_violators(line, &mut frozen, flexing, available);
    }
    let sizes: Vec<Au> = frozen.into_iter().flatten().collect();
    let taken = line.iter().zip(&sizes).fold(Au::ZERO, |sum, (item, size)| {
        sum.saturating_add(*size).saturating_add(item.around)
    });
    (sizes, available.saturating_sub(taken))
}

/// One round of §9.7 step 4: at least one more item is frozen.
fn freeze_violators(
    line: &[ResolvedItem],
    frozen: &mut [Option<Au>],
    flexing: Flexing,
    available: Au,
) {
    let targets = flex_once(line, frozen, flexing, available);
    let clamped: Vec<Au> = line
        .iter()
        .zip(&targets)
        .map(|(item, target)| item.bounds.clamp(*target))
        .collect();
    let violation = clamped
        .iter()
        .zip(&targets)
        .zip(frozen.iter())
        .filter(|(_, frozen)| frozen.is_none())
        .fold(0_i64, |sum, ((used, target), _)| {
            sum.saturating_add(i64::from(used.saturating_sub(*target).raw()))
        });
    for ((slot, used), target) in frozen.iter_mut().zip(clamped).zip(targets) {
        let freezes = match violation.signum() {
            0 => true,
            1 => used > target,
            _ => used < target,
        };
        if slot.is_none() && freezes {
            *slot = Some(used);
        }
    }
}

/// Which flex factor a line uses (CSS Flexbox L1 §9.7.1).
#[derive(Clone, Copy)]
enum Flexing {
    Grow,
    Shrink,
}

impl Flexing {
    fn weight(self, item: &ResolvedItem) -> i64 {
        match self {
            Self::Grow => factor_weight_raw(item.flex.grow()),
            Self::Shrink => shrink_weight(item),
        }
    }

    /// The size of an item this flexing cannot move, frozen at the start: it
    /// has no factor, or its bounds already hold it the other way (§9.7.2).
    fn inflexible(self, item: &ResolvedItem) -> Option<Au> {
        let hypothetical = item.hypothetical();
        let held = match self {
            Self::Grow => item.basis > hypothetical,
            Self::Shrink => item.basis < hypothetical,
        };
        (held || self.weight(item) == 0).then_some(hypothetical)
    }
}

/// The free space shared out over the items not yet frozen; a frozen item
/// keeps its size.
fn flex_once(
    line: &[ResolvedItem],
    frozen: &[Option<Au>],
    flexing: Flexing,
    available: Au,
) -> Vec<Au> {
    let mut bases = Vec::with_capacity(line.len());
    let mut weights = Vec::with_capacity(line.len());
    let mut used = Au::ZERO;
    for (item, &frozen) in line.iter().zip(frozen) {
        let size = frozen.unwrap_or(item.basis);
        used = used.saturating_add(size).saturating_add(item.around);
        bases.push(size);
        weights.push(frozen.map_or_else(|| flexing.weight(item), |_| 0));
    }
    let free = available.saturating_sub(used);
    apply_deltas(&bases, &distribute(free, &weights))
}

fn apply_deltas(bases: &[Au], deltas: &[Au]) -> Vec<Au> {
    bases
        .iter()
        .zip(deltas)
        // A target may go below zero: it then counts as a violation, and the
        // clamp corrects it (CSS Flexbox L1 §9.7).
        .map(|(base, delta)| base.saturating_add(*delta))
        .collect()
}

/// `flex-shrink`'s weight is scaled by the item's own basis (CSS Flexbox L1
/// §9.7.4b) — a bigger item shrinks more for the same factor.
fn shrink_weight(item: &ResolvedItem) -> i64 {
    let factor = factor_weight_raw(item.flex.shrink());
    let basis = i64::from(item.basis.raw().max(0));
    factor.saturating_mul(basis)
}

/// The scale a `FlexFactor` is turned into an integer weight at, before any
/// further arithmetic touches an [`Au`] (`ADR-0016`).
const WEIGHT_SCALE: f32 = 1000.0;

/// The one place a dimensionless `FlexFactor` crosses into `Au`-flavoured
/// integer arithmetic — through [`Au::from_px`], the crate's one sanctioned
/// float-to-fixed-point crossing, the same way [`crate::domain::length::Length::resolve_to_au`]
/// turns a declared magnitude into geometry. Everything downstream of this
/// call (`distribute`) works in plain integer numerator/denominator division.
fn factor_weight_raw(factor: FlexFactor) -> i64 {
    let scaled = Au::from_px(Px::new(factor.value() * WEIGHT_SCALE)).unwrap_or(Au::ZERO);
    i64::from(scaled.raw())
}

// ---- justify-content: main-axis placement within a line (CSS Flexbox L1 §9.4) --

/// Every item's main-axis margins, and the free space left for
/// `justify-content`: `auto` margins take the positive free space in equal
/// shares before it does (CSS Flexbox L1 §8.1).
fn main_margins_of(line: &[ResolvedItem], axis: Axis, leftover: Au) -> (Vec<(Au, Au)>, Au) {
    let mut weights = Vec::with_capacity(line.len().saturating_mul(2));
    for item in line {
        let (leading, trailing) = axis.auto_main_margins(item.metrics);
        weights.push(i64::from(leading));
        weights.push(i64::from(trailing));
    }
    let takers = weights.iter().any(|weight| *weight > 0);
    let shares = distribute(leftover.larger(Au::ZERO), &weights);
    let mut shares = shares.into_iter();
    let margins = line.iter().map(|item| {
        let (leading, trailing) = axis.main_margins(item.metrics.edges().margin());
        let added_before = shares.next().unwrap_or(Au::ZERO);
        let added_after = shares.next().unwrap_or(Au::ZERO);
        (
            leading.saturating_add(added_before),
            trailing.saturating_add(added_after),
        )
    });
    let margins = margins.collect();
    if takers && leftover > Au::ZERO {
        return (margins, Au::ZERO);
    }
    (margins, leftover)
}

/// Where every item's border box starts along the main axis, in **abstract**
/// start-to-end coordinates (main-start is always `0`, regardless of
/// direction) — [`mirror_main_origin`] flips this into physical space for a
/// `*-reverse` direction once the container's main extent is known.
fn abstract_positions(
    line: &[ResolvedItem],
    resolved_mains: &[Au],
    axis: Axis,
    margins: &[(Au, Au)],
    (start, gaps): (Au, Vec<Au>),
    gap: Au,
) -> Vec<(Au, Au)> {
    let count = line.len();
    let mut cursor = start;
    let mut gap_iter = gaps.into_iter();
    let mut placed = Vec::with_capacity(count);
    for ((item, &main_size), &(leading, trailing)) in line.iter().zip(resolved_mains).zip(margins) {
        let border_origin = cursor.saturating_add(leading);
        let border_main = main_size.saturating_add(axis.inner_main(item.metrics));
        placed.push((border_origin, border_main));
        let outer = leading.saturating_add(border_main).saturating_add(trailing);
        cursor = cursor.saturating_add(outer);
        if let Some(space) = gap_iter.next() {
            cursor = cursor.saturating_add(space).saturating_add(gap);
        }
    }
    placed
}

fn justify_offsets(justify: JustifyContent, leftover: Au, count: usize) -> (Au, Vec<Au>) {
    let no_gaps = vec![Au::ZERO; count.saturating_sub(1)];
    if leftover.is_zero() || count == 0 {
        return (Au::ZERO, no_gaps);
    }
    match justify {
        // With no room the `space-*` values fall back to `safe flex-start` or
        // `safe center` (CSS Flexbox L1 §8.2): both start at the main start.
        JustifyContent::SpaceBetween
        | JustifyContent::SpaceAround
        | JustifyContent::SpaceEvenly
            if leftover < Au::ZERO =>
        {
            (Au::ZERO, no_gaps)
        }
        JustifyContent::FlexStart => (Au::ZERO, no_gaps),
        JustifyContent::FlexEnd => (leftover, no_gaps),
        JustifyContent::Center => (center_share(leftover), no_gaps),
        JustifyContent::SpaceBetween => space_between(leftover, count, no_gaps),
        JustifyContent::SpaceAround => {
            slots_to_start_and_gaps(leftover, &around_weights(count), count)
        }
        JustifyContent::SpaceEvenly => {
            slots_to_start_and_gaps(leftover, &vec![1_i64; count.saturating_add(1)], count)
        }
    }
}

fn space_between(leftover: Au, count: usize, no_gaps: Vec<Au>) -> (Au, Vec<Au>) {
    if count < 2 {
        return (Au::ZERO, no_gaps);
    }
    let weights = vec![1_i64; count.saturating_sub(1)];
    (Au::ZERO, distribute(leftover, &weights))
}

fn center_share(leftover: Au) -> Au {
    distribute(leftover, &[1, 1])
        .first()
        .copied()
        .unwrap_or(Au::ZERO)
}

fn around_weights(count: usize) -> Vec<i64> {
    let mut weights = vec![2_i64; count.saturating_add(1)];
    set_ends(&mut weights, 1);
    weights
}

const fn set_ends(weights: &mut [i64], value: i64) {
    if let Some(first) = weights.first_mut() {
        *first = value;
    }
    if let Some(last) = weights.last_mut() {
        *last = value;
    }
}

/// Splits `leftover` over `count + 1` slots (the space before the first item,
/// between every pair, and after the last) and reports the first slot plus the
/// `count - 1` between-item ones — the trailing slot is empty space nothing
/// needs to know the size of.
fn slots_to_start_and_gaps(leftover: Au, weights: &[i64], count: usize) -> (Au, Vec<Au>) {
    let shares = distribute(leftover, weights);
    let start = shares.first().copied().unwrap_or(Au::ZERO);
    let gaps = shares.get(1..count).map(<[Au]>::to_vec).unwrap_or_default();
    (start, gaps)
}

/// Flips an abstract (always start-to-end) main-axis origin into physical
/// space for `row-reverse` / `column-reverse`.
const fn mirror_main_origin(axis: Axis, main_extent: Au, origin: Au, border_size: Au) -> Au {
    if !axis.is_reversed() {
        return origin;
    }
    main_extent
        .saturating_sub(origin)
        .saturating_sub(border_size)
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

// ---- align-content: cross-axis placement of the lines themselves (CSS Flexbox L1 §9.6) --

/// Distributes the container's cross size over its lines. Per spec this only
/// ever has an effect with two or more lines — the early return below is that
/// rule, not an extra simplification.
fn distribute_align_content(
    align_content: AlignContent,
    resolved_cross_total: Au,
    natural_sizes: &[Au],
) -> (Au, Vec<Au>, Vec<Au>) {
    let count = natural_sizes.len();
    let natural_sum = natural_sizes
        .iter()
        .fold(Au::ZERO, |sum, size| sum.saturating_add(*size));
    let leftover = resolved_cross_total.saturating_sub(natural_sum);
    let no_gaps = vec![Au::ZERO; count.saturating_sub(1)];
    if count <= 1 || leftover.is_zero() {
        return (Au::ZERO, natural_sizes.to_vec(), no_gaps);
    }
    match align_content {
        AlignContent::Stretch => (Au::ZERO, stretch_lines(natural_sizes, leftover), no_gaps),
        AlignContent::FlexStart => (Au::ZERO, natural_sizes.to_vec(), no_gaps),
        AlignContent::FlexEnd => (leftover, natural_sizes.to_vec(), no_gaps),
        AlignContent::Center => (center_share(leftover), natural_sizes.to_vec(), no_gaps),
        AlignContent::SpaceBetween => {
            let weights = vec![1_i64; count.saturating_sub(1)];
            (
                Au::ZERO,
                natural_sizes.to_vec(),
                distribute(leftover, &weights),
            )
        }
        AlignContent::SpaceAround => {
            let (start, gaps) = slots_to_start_and_gaps(leftover, &around_weights(count), count);
            (start, natural_sizes.to_vec(), gaps)
        }
    }
}

fn stretch_lines(natural_sizes: &[Au], leftover: Au) -> Vec<Au> {
    let weights = vec![1_i64; natural_sizes.len()];
    let extra = distribute(leftover, &weights);
    natural_sizes
        .iter()
        .zip(extra)
        .map(|(size, share)| size.saturating_add(share))
        .collect()
}

// ---- generic integer proportional distribution -----------------------------

/// Splits `total` proportionally over `weights`, in pure integer arithmetic
/// (`ADR-0016`): each share is `total * weight / sum(weights)`, and the
/// rounding remainder is handed out one raw unit at a time, in order, so the
/// shares always sum back to exactly `total`.
fn distribute(total: Au, weights: &[i64]) -> Vec<Au> {
    let sum = weights
        .iter()
        .fold(0_i64, |acc, weight| acc.saturating_add(*weight));
    if sum == 0 {
        return weights.iter().map(|_| Au::ZERO).collect();
    }
    let raw = i64::from(total.raw());
    let mut shares: Vec<i64> = weights
        .iter()
        .map(|weight| raw.saturating_mul(*weight).checked_div(sum).unwrap_or(0))
        .collect();
    let allocated = shares
        .iter()
        .fold(0_i64, |acc, share| acc.saturating_add(*share));
    let mut leftover = raw.saturating_sub(allocated);
    distribute_leftover(&mut shares, weights, &mut leftover);
    shares
        .into_iter()
        .map(|share| i32::try_from(share).map_or(Au::ZERO, Au::from_raw))
        .collect()
}

/// Hands out the rounding remainder from [`distribute`] one raw unit per
/// weighted slot, in order — deterministic, and bounded (the remainder is
/// always smaller in magnitude than `weights.len()`, so this always
/// terminates within a handful of passes).
fn distribute_leftover(shares: &mut [i64], weights: &[i64], leftover: &mut i64) {
    if *leftover == 0 {
        return;
    }
    let step: i64 = if *leftover > 0 { 1 } else { -1 };
    loop {
        let mut progressed = false;
        for (share, weight) in shares.iter_mut().zip(weights.iter()) {
            if *leftover == 0 {
                return;
            }
            if *weight > 0 {
                *share = share.saturating_add(step);
                *leftover = leftover.saturating_sub(step);
                progressed = true;
            }
        }
        if !progressed {
            return;
        }
    }
}
