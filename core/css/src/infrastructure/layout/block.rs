//! [`BlockLayout`] — the built-in flow-plus-Flexbox [`LayoutEngine`]
//! (`PRD-007` §3.5), delivered in v0.5 B4.
//!
//! This file owns two things: the adapter itself, and the **block** formatting
//! context. A block container stacks its in-flow children vertically, collapsing
//! their vertical margins (CSS 2.1 §8.3.1); a run of consecutive inline-level
//! children is handed to [`inline`] as one anonymous block, which is how
//! `<div>text<p>x</p>more</div>` keeps all three pieces. A block-level box
//! inside an inline child splits that run around it (CSS 2.1 §9.2.1.1, #135),
//! so `<span>aa<div>bb</div>cc</span>` is three rows. A `display: flex`
//! container is handed to [`flex`].
//!
//! Every result is **relative**: a [`BoxFrame`] answers with fragments positioned
//! against its own border-box origin, and the caller translates. Nothing here
//! holds a page-global cursor, which is what lets the three contexts nest
//! without knowing about each other.
//! None of them calls another: each asks the [`driver`] for the boxes inside
//! it, so nesting never deepens the stack (issue #167).

use core::fmt;

use graphics::{Au, Point};

use crate::application::ports::{LayoutEngine, NaturalSizes, TextMeasurer};
use crate::domain::computed::display::Display;
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::computed::intrinsic::IntrinsicSize;
use crate::domain::computed::logical::Direction;
use crate::domain::computed::overflow::OverflowStyle;
use crate::domain::computed::position::PositionType;
use crate::domain::computed::sizing::Sizing;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::{ChildIds, SnapshotId};
use crate::domain::error::CssError;
use crate::domain::font_context::FontContext;
use crate::domain::layout_box_tree::{LayoutBoxTree, LayoutBoxTreeBuilder};
use crate::domain::length::Length;
use crate::domain::limits::{Limits, SizeLimits};
use crate::domain::replaced::DeclaredSize;
use crate::domain::styled_tree::{StyledNode, StyledTree};
use crate::domain::viewport::ViewportConstraints;
use crate::infrastructure::layout::box_model::{self, BoxMetrics, DEFAULT_FONT_SIZE};
use crate::infrastructure::layout::context::{
    BlockInput, BlockResult, BorderBoxSize, ContainingBlock, ContentFlow, LayoutContext,
};
use crate::infrastructure::layout::driver::{self, Request, Step};
use crate::infrastructure::layout::fragment::{Fragment, Fragments, rect_at};
use crate::infrastructure::layout::inline::{InlineFlow, InlineItem};
use crate::infrastructure::layout::margin_collapse::{
    CollapsedMargin, MarginFlow, collapses_at_bottom, collapses_at_top,
};
use crate::infrastructure::layout::replaced::{OwnBox, ReplacedBox};
use crate::infrastructure::layout::{flex, inline};
use crate::infrastructure::no_resources::NoResources;
use crate::infrastructure::text_metrics::MonospaceMetrics;

/// The built-in layout engine: normal flow, an inline formatting context, and
/// Flexbox — measuring text through `M` and asking `N` about the resources of
/// replaced elements (issue #83).
#[derive(Clone)]
pub struct BlockLayout<M = MonospaceMetrics, N = NoResources> {
    measurer: M,
    natural_sizes: N,
}

impl<M: TextMeasurer> BlockLayout<M> {
    /// A layout engine measuring text through `measurer` — received from
    /// parameter — for which no replaced element has a resource.
    #[must_use]
    pub const fn new(measurer: M) -> Self {
        Self {
            measurer,
            natural_sizes: NoResources,
        }
    }
}

impl<M: TextMeasurer, N: NaturalSizes> BlockLayout<M, N> {
    /// The same engine asking `natural_sizes` about every replaced element's
    /// resource (ADR-0028).
    #[must_use]
    pub fn with_natural_sizes<S: NaturalSizes>(self, natural_sizes: S) -> BlockLayout<M, S> {
        BlockLayout {
            measurer: self.measurer,
            natural_sizes,
        }
    }
}

impl BlockLayout<MonospaceMetrics> {
    /// A layout engine measuring text with the deterministic
    /// [`MonospaceMetrics`].
    #[must_use]
    pub const fn monospace() -> Self {
        Self::new(MonospaceMetrics::new())
    }
}

impl<M: TextMeasurer + Default> Default for BlockLayout<M> {
    fn default() -> Self {
        Self::new(M::default())
    }
}

impl<M: TextMeasurer, N: NaturalSizes> fmt::Debug for BlockLayout<M, N> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BlockLayout")
    }
}

impl<M: TextMeasurer + Send + Sync, N: NaturalSizes> LayoutEngine for BlockLayout<M, N> {
    fn layout(
        &self,
        styled: &StyledTree,
        constraints: &ViewportConstraints,
    ) -> Result<LayoutBoxTree, CssError> {
        let context = LayoutContext::new(styled, &self.measurer, &self.natural_sizes);
        let root = styled.root();
        let mut builder = LayoutBoxTreeBuilder::new();
        if !generates_box(&context, root) {
            return Ok(builder.finish(None));
        }
        let viewport = ContainingBlock::new(constraints.width(), Some(constraints.height()));
        let input = BlockInput::new(viewport, DEFAULT_FONT_SIZE);
        let result = driver::run(&context, Request::Box(root, input))?;
        let placed = place_root(result);
        builder.push_all(placed.to_boxes());
        Ok(builder.finish(Some(root)))
    }
}

/// The root box sits at the viewport origin, offset by its own left margin and
/// by the margin that escaped its top edge.
fn place_root(result: BlockResult) -> Fragments {
    let edges = result.edges();
    let margin = edges.margin();
    let vertical = result.top_margin().resolve();
    let horizontal = margin.left();
    result.into_fragments().translated(horizontal, vertical)
}

fn generates_box<M: TextMeasurer>(context: &LayoutContext<'_, M>, node: SnapshotId) -> bool {
    let Ok(styled) = context.node(node) else {
        return false;
    };
    if styled.is_foreign_descendant() {
        return false;
    }
    !display_of(styled).is_none()
}

const fn display_of(styled: &StyledNode) -> Display {
    let style = styled.style();
    style.display()
}

/// One box being laid out inside the containing block its input describes:
/// its own metrics are resolved, its contents still in progress.
pub(crate) struct BoxFrame<'tree, M> {
    node: &'tree StyledNode,
    input: BlockInput,
    font_size: Au,
    resolved: Resolved,
    content: Content<'tree, M>,
}

/// The formatting context a box's children are in.
enum Content<'tree, M> {
    /// A replaced box: its children are never laid out.
    Replaced,
    Block(Box<BlockFrame>),
    Flex(Box<flex::FlexFrame<'tree, M>>),
}

impl<'tree, M: TextMeasurer> BoxFrame<'tree, M> {
    pub(crate) fn open(
        context: &'tree LayoutContext<'tree, M>,
        node_id: SnapshotId,
        input: BlockInput,
    ) -> Result<Self, CssError> {
        let node = context.node(node_id)?;
        let style = node.style();
        let font_size = box_model::font_size_of(style, context.fonts(input.parent_font_size()));
        let metrics =
            box_model::resolve(style, context.fonts(font_size), input.containing_width())?;
        let authored = DeclaredSize::new(metrics.width(), metrics.height());
        // A size forced on a replaced box carries its ratio to the other axis.
        let forced = DeclaredSize::new(
            input.forced_content_width().or_else(|| metrics.width()),
            input.forced_content_height().or_else(|| metrics.height()),
        );
        // A forced size is already the used one: its axis takes no boundary.
        let limits = SizeLimits {
            width: unforced(input.forced_content_width(), metrics.limits().width),
            height: unforced(input.forced_content_height(), metrics.limits().height),
        };
        let replaced = OwnBox::of(context, node).replaced_box(forced, authored, limits);
        let content_width = input
            .forced_content_width()
            .or_else(|| replaced.map(ReplacedBox::width))
            .unwrap_or_else(|| metrics.content_width_within(input.containing_width()));
        let metrics = if is_block_level_in_flow(context, node)? {
            metrics.with_auto_margins_filled(input.containing_width(), content_width)
        } else {
            metrics
        };
        let inner = ContainingBlock::new(content_width, definite_content_height(metrics, input));
        let formatting = match replaced {
            Some(_) => Content::Replaced,
            None => Content::open(context, node, inner, font_size)?,
        };
        Ok(Self {
            node,
            input,
            font_size,
            resolved: Resolved::new(metrics, content_width, replaced),
            content: formatting,
        })
    }

    pub(crate) fn resume(
        &mut self,
        context: &'tree LayoutContext<'tree, M>,
        answer: Option<BlockResult>,
    ) -> Result<Step<BlockResult>, CssError> {
        let step = match &mut self.content {
            Content::Replaced => Step::Done(ContentFlow::empty()),
            Content::Block(block) => block.resume(context, answer)?,
            Content::Flex(flex) => flex.resume(answer)?,
        };
        let children = match step {
            Step::Need(request) => return Ok(Step::Need(request)),
            Step::Done(children) => children,
        };
        if let Some(height) = self.clamped_flex_height(children.height()) {
            self.lay_out_again_at(context, height)?;
            return self.resume(context, None);
        }
        self.finish(context, children).map(Step::Done)
    }

    /// The height `min-height` / `max-height` give a flex container whose own
    /// height is `auto`, when its content asks for another — its items flex,
    /// justify and stretch against it.
    fn clamped_flex_height(&self, content: Au) -> Option<Au> {
        if !matches!(self.content, Content::Flex(_)) {
            return None;
        }
        if definite_content_height(self.resolved.metrics, self.input).is_some() {
            return None;
        }
        let used = self.resolved.metrics.limits().height.clamp(content);
        (used != content).then_some(used)
    }

    /// Opens the formatting context again with the content height pinned, so
    /// that this happens once.
    fn lay_out_again_at(
        &mut self,
        context: &'tree LayoutContext<'tree, M>,
        height: Au,
    ) -> Result<(), CssError> {
        self.input = self.input.with_forced_content_height(height);
        let inner = ContainingBlock::new(self.resolved.content_width, Some(height));
        self.content = Content::open(context, self.node, inner, self.font_size)?;
        Ok(())
    }

    fn finish(
        &self,
        context: &LayoutContext<'_, M>,
        children: ContentFlow,
    ) -> Result<BlockResult, CssError> {
        let result = assemble(context, self.node, self.resolved, children, self.input)?;
        let direction = containing_direction(context, self.node);
        Ok(apply_relative_insets(
            self.node.style(),
            RelativeFrame::new(context.fonts(self.font_size), direction, self.input),
            result,
        ))
    }
}

impl<'tree, M: TextMeasurer> Content<'tree, M> {
    fn open(
        context: &'tree LayoutContext<'tree, M>,
        node: &'tree StyledNode,
        inner: ContainingBlock,
        font_size: Au,
    ) -> Result<Self, CssError> {
        if display_of(node) == Display::Flex {
            let flex = flex::FlexFrame::open(context, node, inner, font_size)?;
            return Ok(Self::Flex(Box::new(flex)));
        }
        let segments = segments_of(context, node)?;
        let align = node.style().text_align();
        let flowing = Flowing::new(inner, font_size, align);
        Ok(Self::Block(Box::new(BlockFrame::new(segments, flowing))))
    }
}

/// Whether `node` is a block-level box in normal flow — neither an atomic
/// inline nor a flex item, which place their `auto` margins differently.
fn is_block_level_in_flow<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Result<bool, CssError> {
    if node.is_atomic_inline() {
        return Ok(false);
    }
    let Some(parent) = node.parent() else {
        return Ok(true);
    };
    Ok(context.node(parent)?.style().display() != Display::Flex)
}

/// The content height this box's children may resolve percentages against: a
/// forced height (a flex item) or a declared one, never the height its
/// content will produce (CSS 2.1 §10.5).
fn definite_content_height(metrics: BoxMetrics, input: BlockInput) -> Option<Au> {
    input
        .forced_content_height()
        .or_else(|| metrics.used_height())
}

/// The boundaries of an axis, or none when its size is forced.
const fn unforced(forced: Option<Au>, limits: Limits) -> Limits {
    match forced {
        Some(_) => Limits::NONE,
        None => limits,
    }
}

/// The `direction` of `node`'s containing block — its parent's — which decides
/// the horizontal inset of `position: relative` (CSS 2.1 §9.4.3). The root,
/// with no styled parent, falls back to its own.
fn containing_direction<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Direction {
    let parent_style = node
        .parent()
        .and_then(|parent| context.node(parent).ok())
        .map_or_else(|| node.style(), StyledNode::style);
    parent_style.logical().context().direction()
}

/// What a relative offset is measured against: the box's font sizes (for
/// `em` and `rem`), its containing block's direction and its containing block's size.
#[derive(Clone, Copy)]
struct RelativeFrame {
    fonts: FontContext,
    direction: Direction,
    input: BlockInput,
}

impl RelativeFrame {
    const fn new(fonts: FontContext, direction: Direction, input: BlockInput) -> Self {
        Self {
            fonts,
            direction,
            input,
        }
    }

    /// Which horizontal inset wins when both are set: `left` in `ltr`,
    /// `right` in `rtl` (CSS 2.1 §9.4.3).
    const fn horizontal_precedence(self) -> InsetPrecedence {
        match self.direction {
            Direction::Rtl => InsetPrecedence::EndWins,
            Direction::Ltr => InsetPrecedence::StartWins,
        }
    }
}

/// Applies the visual offset of `position: relative` to a laid-out result.
///
/// A relatively-positioned box keeps its normal-flow position for purposes of
/// margin collapse and sibling layout; only its paint rect shifts (CSS 2.1
/// §9.4.3, CSS Positioned Layout L3 §3.4). When every inset is `auto` — the
/// common case — this is a no-op.
fn apply_relative_insets(
    style: &ComputedStyle,
    frame: RelativeFrame,
    result: BlockResult,
) -> BlockResult {
    let position = style.position();
    if position.position() != PositionType::Relative {
        return result;
    }
    let horizontal = Opposed::new(position.left(), position.right());
    let dx = relative_offset(
        horizontal,
        frame.horizontal_precedence(),
        frame.fonts,
        Some(frame.input.containing_width()),
    );
    let vertical = Opposed::new(position.top(), position.bottom());
    let dy = relative_offset(
        vertical,
        InsetPrecedence::StartWins,
        frame.fonts,
        frame.input.containing_height(),
    );
    result.with_relative_offset(dx, dy)
}

/// The two insets of one axis: `left`/`right` or `top`/`bottom`.
#[derive(Clone, Copy)]
struct Opposed {
    start: Sizing,
    end: Sizing,
}

impl Opposed {
    const fn new(start: Sizing, end: Sizing) -> Self {
        Self { start, end }
    }
}

/// Which of two non-`auto` opposing insets decides the offset.
#[derive(Clone, Copy)]
enum InsetPrecedence {
    /// `left` / `top`: always so vertically, and horizontally in `ltr`.
    StartWins,
    /// `right`: horizontally in `rtl`.
    EndWins,
}

/// CSS 2.1 §9.4.3: the start inset (`left` / `top`) moves the box by its own
/// value and the end inset (`right` / `bottom`) by minus its value; when only
/// one is set it decides, when both are set `precedence` does, and both
/// `auto` leaves the box in place.
fn relative_offset(
    insets: Opposed,
    precedence: InsetPrecedence,
    fonts: FontContext,
    basis: Option<Au>,
) -> Au {
    let start = resolve_inset(insets.start, fonts, basis);
    let end = resolve_inset(insets.end, fonts, basis).map(|offset| Au::ZERO.saturating_sub(offset));
    let offset = match precedence {
        InsetPrecedence::StartWins => start.or(end),
        InsetPrecedence::EndWins => end.or(start),
    };
    offset.unwrap_or(Au::ZERO)
}

/// Resolves one inset to an [`Au`] offset, or `None` when it behaves as `auto`.
///
/// A percentage resolves against `basis` — the containing block's width for
/// `left` / `right`, its height for `top` / `bottom` (CSS 2.1 §9.3.2) — and
/// against an indefinite height it computes to `auto`.
fn resolve_inset(sizing: Sizing, fonts: FontContext, basis: Option<Au>) -> Option<Au> {
    let Sizing::Fixed(length) = sizing else {
        return None;
    };
    let reference = percentage_basis(length, basis)?;
    length.resolve_to_au(fonts, reference)
}

/// What a length's percentage is measured against: `basis` itself, which a
/// percentage needs to be definite; any other length ignores it.
fn percentage_basis(length: Length, basis: Option<Au>) -> Option<Au> {
    if length.is_percentage() {
        return basis;
    }
    Some(basis.unwrap_or(Au::ZERO))
}

/// What resolving a node's own box produced, before its children are folded
/// in — and, for a replaced element, the box its resource gives it.
#[derive(Clone, Copy)]
struct Resolved {
    metrics: BoxMetrics,
    content_width: Au,
    replaced: Option<ReplacedBox>,
}

impl Resolved {
    const fn new(metrics: BoxMetrics, content_width: Au, replaced: Option<ReplacedBox>) -> Self {
        Self {
            metrics,
            content_width,
            replaced,
        }
    }

    /// The content height a replaced box takes when nothing forces one.
    fn replaced_height(self) -> Option<Au> {
        self.replaced.map(ReplacedBox::height)
    }

    /// Whether this box's own size came from a replaced element rather than
    /// child content.
    const fn is_replaced(self) -> bool {
        self.replaced.is_some()
    }

    /// What this box reports about its resource: a replaced box's marker, else
    /// `Resolved`.
    fn marker(self) -> IntrinsicSize {
        self.replaced
            .map_or(IntrinsicSize::Resolved, ReplacedBox::marker)
    }
}

/// Folds a box's own metrics and its children's flow into one [`BlockResult`],
/// applying the two margin-collapsing decisions only a parent can make.
fn assemble<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
    resolved: Resolved,
    children: ContentFlow,
    input: BlockInput,
) -> Result<BlockResult, CssError> {
    let metrics = resolved.metrics;
    let edges = metrics.edges();
    let margin = edges.margin();
    let child_margins = child_margins_of(context, node)?;
    let (top_margin, children_offset) = top_arrangement(
        collapses_at_top(edges) && child_margins.adjoin_own(),
        CollapsedMargin::from_length(margin.top()),
        children.leading_margin(),
    );
    let adjoins = collapses_at_bottom(edges, metrics.height()) && child_margins.adjoin_own();
    // The margins adjoin while the computed height is `auto` (CSS 2.2 §8.3.1).
    // Where `min-height` / `max-height` then move the box's bottom edge, the
    // last child's margin is dropped rather than moved past it, as browsers do.
    let used = children.height().saturating_add(children_offset);
    let bound = metrics.limits().height.clamp(used) != used;
    let own_bottom = CollapsedMargin::from_length(margin.bottom());
    let (bottom_margin, trailing_extra) = if adjoins && bound {
        (own_bottom, Au::ZERO)
    } else {
        bottom_arrangement(adjoins, own_bottom, children.trailing_margin())
    };
    let natural_height = resolved.replaced_height().unwrap_or_else(|| {
        children
            .height()
            .saturating_add(children_offset)
            .saturating_add(trailing_extra)
    });
    let content_height = resolved.replaced_height().map_or_else(
        || {
            definite_content_height(metrics, input)
                .unwrap_or_else(|| metrics.limits().height.clamp(natural_height))
        },
        |height| input.forced_content_height().unwrap_or(height),
    );
    let flow = flow_of(&children, metrics, content_height, input, child_margins);
    let fragments = assemble_fragments(
        context,
        node,
        resolved,
        children,
        children_offset,
        content_height,
    )?;
    let size = BorderBoxSize::new(
        metrics.border_box_width(resolved.content_width),
        metrics.border_box_height(content_height),
    );
    Ok(BlockResult::new(
        size,
        edges,
        collapsed_pair(flow, top_margin, bottom_margin),
        flow,
        fragments,
    )
    .with_natural_height(natural_height))
}

/// Whether a box's children's margins may adjoin its own (CSS 2.1 §8.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChildMargins {
    /// An ordinary block: its first and last child's margins may collapse
    /// with its own, and its own two margins may collapse through it.
    Adjoin,
    /// A box that starts a new block formatting context (CSS 2.1 §9.4.1): it
    /// keeps its children's margins inside and its own two margins apart.
    Contained,
}

impl ChildMargins {
    const fn adjoin_own(self) -> bool {
        matches!(self, Self::Adjoin)
    }
}

/// How `node`'s children's margins relate to its own: contained when `node`
/// starts a new formatting context — an atomic inline (an `inline-block`, or a
/// replaced element with `display: inline`), a scroll container, the root
/// element and the document box above it (block formatting contexts), or a
/// flex item (whatever context its contents start) — and adjoining otherwise.
fn child_margins_of<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Result<ChildMargins, CssError> {
    if node.is_atomic_inline() {
        return Ok(ChildMargins::Contained);
    }
    let Some(parent_id) = node.parent() else {
        return Ok(ChildMargins::Contained);
    };
    let parent = context.node(parent_id)?;
    let contained = is_scroll_container(node, parent)
        || parent.parent().is_none()
        || parent.style().display() == Display::Flex;
    if contained {
        return Ok(ChildMargins::Contained);
    }
    Ok(ChildMargins::Adjoin)
}

/// Whether `node` is laid out as a scroll container. The root's first
/// `<body>` gives its `overflow` to the viewport while the root's is
/// `visible` (CSS Overflow L3 §3.3), so its used value is `visible` — the
/// common `body { overflow-x: hidden }` must not stop its margins collapsing.
/// Its computed value, which its children inherit, is untouched.
pub(crate) fn is_scroll_container(node: &StyledNode, parent: &StyledNode) -> bool {
    let gives_overflow_to_viewport =
        node.is_body_of_root() && parent.style().overflow() == OverflowStyle::initial();
    node.style().overflow().is_scroll_container() && !gives_overflow_to_viewport
}

/// A box that collapses through reports **one** margin set holding all four
/// adjoining margins; a separated box reports its two ends.
const fn collapsed_pair(
    flow: MarginFlow,
    top: CollapsedMargin,
    bottom: CollapsedMargin,
) -> (CollapsedMargin, CollapsedMargin) {
    if flow.collapses_through() {
        return (top.adjoin(bottom), CollapsedMargin::ZERO);
    }
    (top, bottom)
}

/// The margin escaping this box's top edge, and how far its children start
/// below the content-box top.
const fn top_arrangement(
    collapses: bool,
    own: CollapsedMargin,
    leading: CollapsedMargin,
) -> (CollapsedMargin, Au) {
    if collapses {
        return (own.adjoin(leading), Au::ZERO);
    }
    (own, leading.resolve())
}

/// The margin escaping this box's bottom edge, and how much extra content
/// height the last child's margin claims.
const fn bottom_arrangement(
    collapses: bool,
    own: CollapsedMargin,
    trailing: CollapsedMargin,
) -> (CollapsedMargin, Au) {
    if collapses {
        return (own.adjoin(trailing), Au::ZERO);
    }
    (own, trailing.resolve())
}

/// Whether this box's own top and bottom margins end up adjoining: nothing of
/// its own may separate them, its children must have collapsed through too,
/// and it must not start a block formatting context (CSS 2.1 §8.3.1).
const fn flow_of(
    children: &ContentFlow,
    metrics: BoxMetrics,
    content_height: Au,
    input: BlockInput,
    child_margins: ChildMargins,
) -> MarginFlow {
    let separated = !child_margins.adjoin_own()
        || !children.flow().collapses_through()
        || !content_height.is_zero()
        || !metrics.inner_vertical().is_zero()
        || metrics.height().is_some()
        || input.forced_content_height().is_some();
    if separated {
        return MarginFlow::Separated;
    }
    MarginFlow::CollapsesThrough
}

/// This box's own fragment first (document order), then its children's, moved
/// into the content box. `content_height` is exactly what `assemble` already
/// resolved via `used_content_height` — computed once, so the fragment drawn
/// here and the border-box height `assemble` reports can never disagree.
fn assemble_fragments<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
    resolved: Resolved,
    children: ContentFlow,
    children_offset: Au,
    content_height: Au,
) -> Result<Fragments, CssError> {
    let metrics = resolved.metrics;
    let edges = metrics.edges();
    let inset = content_inset(metrics);
    let own = Fragment::new(
        node.node(),
        rect_at(inset, resolved.content_width, content_height),
        edges,
        resolved.marker(),
        fragment_children(context, node, resolved)?,
    );
    let mut fragments = Fragments::one(own);
    let vertical = inset.vertical().saturating_add(children_offset);
    fragments.absorb(
        children
            .into_fragments()
            .translated(inset.horizontal(), vertical),
    );
    Ok(fragments)
}

/// The offset from the border-box origin to the content-box origin.
const fn content_inset(metrics: BoxMetrics) -> Point {
    let edges = metrics.edges();
    let border = edges.border();
    let padding = edges.padding();
    Point::new(
        border.left().saturating_add(padding.left()),
        border.top().saturating_add(padding.top()),
    )
}

fn fragment_children<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
    resolved: Resolved,
) -> Result<ChildIds, CssError> {
    if resolved.is_replaced() {
        return Ok(ChildIds::new());
    }
    box_generating_children(context, node)
}

fn box_generating_children<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Result<ChildIds, CssError> {
    let mut kept = Vec::new();
    for child in node.children().iter() {
        let styled = context.node(child)?;
        keep_if_boxed(&mut kept, styled, child);
    }
    Ok(ChildIds::from_ids(kept))
}

fn keep_if_boxed(kept: &mut Vec<SnapshotId>, styled: &StyledNode, child: SnapshotId) {
    if display_of(styled).is_none() {
        return;
    }
    kept.push(child);
}

// ---- the block formatting context ----------------------------------------

/// One stretch of a block container's children: a run of inline-level boxes
/// forming an anonymous block, one block-level box, or — for a childless node
/// carrying text of its own (an `<input>` label) — that text as the container's
/// only line content.
pub(crate) enum Segment {
    Inline(Vec<InlineItem>),
    Block(SnapshotId),
    OwnText(SnapshotId),
}

/// Splits the in-flow children into runs of inline-level boxes and single
/// block-level boxes, in document order. A node carrying text of its own
/// contributes itself, so it still gets a line box.
pub(crate) fn segments_of<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Result<Vec<Segment>, CssError> {
    let mut segments = Vec::new();
    for child in node.children().iter() {
        push_child(context, &mut segments, child)?;
    }
    push_own_text(node, &mut segments);
    Ok(segments)
}

fn push_child<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    segments: &mut Vec<Segment>,
    child: SnapshotId,
) -> Result<(), CssError> {
    let styled = context.node(child)?;
    let display = display_of(styled);
    if display.is_none() {
        return Ok(());
    }
    if display.is_inline_level() {
        return push_inline_child(context, segments, child);
    }
    segments.push(Segment::Block(child));
    Ok(())
}

/// An inline-level child joins the current run of line boxes. A block-level
/// box inside it splits that run (CSS 2.1 §9.2.1.1): the child's content
/// before the block stays in the run, the block is stacked as its own
/// segment, and the content after it opens the next run — which later inline
/// siblings join.
fn push_inline_child<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    segments: &mut Vec<Segment>,
    child: SnapshotId,
) -> Result<(), CssError> {
    let mut after = None;
    for block in inline::block_descendants(context, child)?.iter() {
        push_inline(segments, InlineItem::between(child, after, Some(block)));
        segments.push(Segment::Block(block));
        after = Some(block);
    }
    push_inline(segments, InlineItem::between(child, after, None));
    Ok(())
}

fn push_inline(segments: &mut Vec<Segment>, item: InlineItem) {
    if let Some(Segment::Inline(items)) = segments.last_mut() {
        items.push(item);
        return;
    }
    segments.push(Segment::Inline(vec![item]));
}

fn push_own_text(node: &StyledNode, segments: &mut Vec<Segment>) {
    if !segments.is_empty() || node.text().is_none() {
        return;
    }
    segments.push(Segment::OwnText(node.node()));
}

/// A block formatting context in progress: the segments still to stack, and
/// the run of line boxes being laid out, if any.
struct BlockFrame {
    segments: std::vec::IntoIter<Segment>,
    flowing: Flowing,
    stack: BlockStack,
    run: Option<InlineFlow>,
}

impl BlockFrame {
    fn new(segments: Vec<Segment>, flowing: Flowing) -> Self {
        Self {
            segments: segments.into_iter(),
            flowing,
            stack: BlockStack::new(),
            run: None,
        }
    }

    /// Stacks segments until one needs a box laid out. `answer` is that box:
    /// an atomic inline of the run in progress, or else a block child.
    fn resume<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        mut answer: Option<BlockResult>,
    ) -> Result<Step<ContentFlow>, CssError> {
        loop {
            if let Some(run) = self.run.as_mut() {
                let lines = match run.resume(context, answer.take())? {
                    Step::Need(request) => return Ok(Step::Need(request)),
                    Step::Done(lines) => lines,
                };
                self.stack.absorb_lines(lines);
                self.run = None;
            }
            if let Some(result) = answer.take() {
                self.stack.absorb_block(result);
            }
            let Some(segment) = self.segments.next() else {
                let stack = core::mem::replace(&mut self.stack, BlockStack::new());
                return Ok(Step::Done(stack.finish()));
            };
            if let Some(request) = self.start(context, segment)? {
                return Ok(Step::Need(request));
            }
        }
    }

    fn start<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        segment: Segment,
    ) -> Result<Option<Request>, CssError> {
        let flowing = self.flowing;
        match segment {
            Segment::Block(child) => return Ok(Some(Request::Box(child, flowing.nested()))),
            Segment::Inline(items) => {
                self.run = Some(InlineFlow::new(items, flowing.nested(), flowing.align));
            }
            Segment::OwnText(node) => {
                let lines =
                    inline::layout_own_text(context, node, flowing.nested(), flowing.align)?;
                self.stack.absorb_lines(lines);
            }
        }
        Ok(None)
    }
}

/// The four values every segment of one block formatting context shares.
#[derive(Clone, Copy)]
struct Flowing {
    inner: ContainingBlock,
    font_size: Au,
    align: TextAlign,
}

impl Flowing {
    const fn new(inner: ContainingBlock, font_size: Au, align: TextAlign) -> Self {
        Self {
            inner,
            font_size,
            align,
        }
    }

    /// The input every child of this container is laid out with: this
    /// container's content box as its containing block.
    const fn nested(self) -> BlockInput {
        BlockInput::new(self.inner, self.font_size)
    }
}

/// The running state of one block formatting context: where the next box goes,
/// which margins are still adjoining, and what has been placed so far.
struct BlockStack {
    cursor: Au,
    pending: CollapsedMargin,
    leading: Option<CollapsedMargin>,
    fragments: Fragments,
    flow: MarginFlow,
}

impl BlockStack {
    const fn new() -> Self {
        Self {
            cursor: Au::ZERO,
            pending: CollapsedMargin::ZERO,
            leading: None,
            fragments: Fragments::new(),
            flow: MarginFlow::CollapsesThrough,
        }
    }

    /// Places a block child below what is stacked so far.
    fn absorb_block(&mut self, result: BlockResult) {
        self.pending = self.pending.adjoin(result.top_margin());
        self.hoist_leading();
        let vertical = self.cursor.saturating_add(self.pending.resolve());
        let edges = result.edges();
        let margin = edges.margin();
        self.place(result, margin.left(), vertical);
    }

    /// Places one anonymous block of line boxes: it separates the margins on
    /// either side of it, so nothing collapses through. One that holds no
    /// line box — a whitespace-only run between blocks, the empty side of a
    /// block-in-inline split — is not there at all for margins (CSS 2.1
    /// §8.3.1, §9.2.1.1): they collapse through it.
    fn absorb_lines(&mut self, flow: ContentFlow) {
        if flow.is_vacant() {
            return;
        }
        self.leading.get_or_insert(CollapsedMargin::ZERO);
        let vertical = self.cursor.saturating_add(self.pending.resolve());
        let height = flow.height();
        self.fragments
            .absorb(flow.into_fragments().translated(Au::ZERO, vertical));
        self.cursor = vertical.saturating_add(height);
        self.pending = CollapsedMargin::ZERO;
        self.flow = MarginFlow::Separated;
    }

    /// The first in-flow child's top margin does not push it down inside this
    /// container: it escapes upward, and the parent decides whether it collapses
    /// with the container's own top margin.
    const fn hoist_leading(&mut self) {
        if self.leading.is_some() {
            return;
        }
        self.leading = Some(self.pending);
        self.pending = CollapsedMargin::ZERO;
    }

    fn place(&mut self, result: BlockResult, horizontal: Au, vertical: Au) {
        let height = result.height();
        let flow = result.flow();
        let bottom = result.bottom_margin();
        self.fragments
            .absorb(result.into_fragments().translated(horizontal, vertical));
        if flow.collapses_through() {
            return;
        }
        self.cursor = vertical.saturating_add(height);
        self.pending = bottom;
        self.flow = MarginFlow::Separated;
    }

    fn finish(self) -> ContentFlow {
        let leading = self.leading.unwrap_or(CollapsedMargin::ZERO);
        ContentFlow::new(self.cursor, self.fragments)
            .with_margins(leading, self.pending)
            .with_flow(self.flow)
    }
}
