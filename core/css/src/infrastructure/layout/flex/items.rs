//! Flex item sizing (CSS Flexbox L1 §9.2, §4.5): each item's flex base size,
//! the automatic minimum it never shrinks below and, in a `column`, its width.
//!
//! An element item's content sizes come from the intrinsic widths
//! (`intrinsic.rs`) in a `row`, and from laying it out in a `column`.

use std::rc::Rc;

use graphics::Au;

use super::{Axis, FlexContext};
use crate::application::ports::TextMeasurer;
use crate::domain::computed::flex::{AlignItems, FlexStyle};
use crate::domain::computed::sizing::{BoxSizing, Sizing};
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::{CssError, CssStage};
use crate::domain::font_context::FontContext;
use crate::domain::limits::Limits;
use crate::domain::replaced::DeclaredSize;
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::block::is_scroll_container;
use crate::infrastructure::layout::box_model::{self, BoxMetrics};
use crate::infrastructure::layout::context::{BlockInput, BlockResult};
use crate::infrastructure::layout::driver::{Request, Step};
use crate::infrastructure::layout::flex_children::FlexChild;
use crate::infrastructure::layout::inline::TextSequence;
use crate::infrastructure::layout::replaced::{OwnBox, ReplacedBox};

/// What an item holds: an element's box, or an anonymous run of text.
#[derive(Clone)]
pub(super) enum ItemContent {
    Box(SnapshotId),
    Text(Rc<TextSequence>),
}

/// One item before the line is resolved.
#[derive(Clone)]
pub(super) struct ResolvedItem {
    pub content: ItemContent,
    pub flex: FlexStyle,
    pub metrics: BoxMetrics,
    /// The flex base size, a content size.
    pub basis: Au,
    /// The content sizes the item is never flexed below or above.
    pub bounds: Limits,
    /// Margin, border and padding on the main axis.
    pub around: Au,
    /// The content width a `column` forces on the item; `None` leaves it to
    /// the item's own box.
    pub cross_width: Option<Au>,
    /// A `column` item's content-height layout, reused when flexing leaves its
    /// height alone.
    pub measured: Option<BlockResult>,
}

impl ResolvedItem {
    /// The flex base size under the item's bounds.
    pub const fn hypothetical(&self) -> Au {
        self.bounds.clamp(self.basis)
    }

    /// The hypothetical main size of the margin box.
    pub const fn outer_hypothetical(&self) -> Au {
        self.hypothetical().saturating_add(self.around)
    }
}

/// The items of one container being sized, one after another.
pub(super) struct ItemSizing {
    children: std::vec::IntoIter<FlexChild>,
    /// The element item whose widths or layout were asked for.
    asked: Option<SnapshotId>,
    items: Vec<ResolvedItem>,
}

impl ItemSizing {
    pub fn new(children: Vec<FlexChild>) -> Self {
        Self {
            items: Vec::with_capacity(children.len()),
            children: children.into_iter(),
            asked: None,
        }
    }

    pub fn resume<M: TextMeasurer>(
        &mut self,
        flex_ctx: FlexContext<'_, M>,
        mut answer: Option<BlockResult>,
    ) -> Result<Step<Vec<ResolvedItem>>, CssError> {
        loop {
            if let Some(id) = self.asked {
                match box_item(flex_ctx, id, answer.take())? {
                    Step::Need(request) => return Ok(Step::Need(request)),
                    Step::Done(item) => self.items.push(item),
                }
                self.asked = None;
            }
            match self.children.next() {
                None => return Ok(Step::Done(core::mem::take(&mut self.items))),
                Some(FlexChild::Box(id)) => self.asked = Some(id),
                Some(FlexChild::Text(nodes)) => self.items.push(text_item(flex_ctx, nodes)?),
            }
        }
    }
}

/// An element item's own style, resolved.
#[derive(Clone, Copy)]
struct Element<'tree> {
    id: SnapshotId,
    node: &'tree StyledNode,
    metrics: BoxMetrics,
    fonts: FontContext,
}

impl<'tree> Element<'tree> {
    const fn style(self) -> &'tree ComputedStyle {
        self.node.style()
    }
}

fn box_item<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    id: SnapshotId,
    answer: Option<BlockResult>,
) -> Result<Step<ResolvedItem>, CssError> {
    let node = flex_ctx.context.node(id)?;
    let style = node.style();
    let context = flex_ctx.context;
    let font_size = box_model::font_size_of(style, context.fonts(flex_ctx.font_size));
    let fonts = context.fonts(font_size);
    let metrics = box_model::resolve(style, fonts, flex_ctx.inner.width())?;
    let element = Element {
        id,
        node,
        metrics,
        fonts,
    };
    if flex_ctx.axis.is_row() {
        return row_item(flex_ctx, element);
    }
    column_item(flex_ctx, element, answer)
}

fn row_item<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
) -> Result<Step<ResolvedItem>, CssError> {
    let Some(widths) = flex_ctx.context.widths(element.id) else {
        return Ok(Step::Need(Request::Widths(element.id, flex_ctx.font_size)));
    };
    let content = widths.content();
    let basis = base_size(flex_ctx, element, element.metrics.width(), content.max);
    let constraints = element.style().constraints();
    let bounds = bounds(
        flex_ctx,
        element,
        (constraints.min_width(), constraints.max_width()),
        element.metrics.width(),
        content.min,
    )?;
    Ok(Step::Done(resolved(flex_ctx.axis, element, basis, bounds)))
}

/// A `column` item: its width first (shrink-to-fit unless it stretches), then
/// a layout at that width for the height of its content.
fn column_item<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    answer: Option<BlockResult>,
) -> Result<Step<ResolvedItem>, CssError> {
    let align = element
        .style()
        .flex()
        .align_self()
        .resolve(flex_ctx.align_items);
    let stretches = matches!(align, AlignItems::Stretch)
        && !flex_ctx.axis.has_auto_cross_margin(element.metrics);
    // A replaced box ignores the width around it, so it is the one item that
    // has to be told to stretch and the one never told to shrink-wrap.
    let fitted = element.metrics.width().is_none() && stretches == element.node.is_replaced();
    let mut cross_width = None;
    if fitted {
        let available = available_width(flex_ctx, element.metrics);
        let limits = element.metrics.limits().width;
        if stretches {
            cross_width = Some(limits.clamp(available));
        } else {
            let Some(widths) = flex_ctx.context.widths(element.id) else {
                return Ok(Step::Need(Request::Widths(element.id, flex_ctx.font_size)));
            };
            cross_width = Some(limits.clamp(widths.fit(available)));
        }
    }
    let Some(measured) = answer else {
        let input = measuring_input(flex_ctx, element, cross_width);
        return Ok(Step::Need(Request::Remembered(element.id, input)));
    };
    let declared = element.metrics.height();
    let content = content_height(flex_ctx, element, cross_width, &measured);
    let basis = base_size(flex_ctx, element, declared, content);
    let constraints = element.style().constraints();
    let bounds = bounds(
        flex_ctx,
        element,
        (constraints.min_height(), constraints.max_height()),
        declared,
        content,
    )?;
    let mut item = resolved(flex_ctx.axis, element, basis, bounds);
    item.cross_width = cross_width;
    item.measured = Some(measured);
    Ok(Step::Done(item))
}

/// How tall a `column` item's content is. A replaced box's follows from its
/// resource at the item's width, not from the `height` it declares (CSS Flexbox
/// L1 §4.5).
fn content_height<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    cross_width: Option<Au>,
    measured: &BlockResult,
) -> Au {
    let width = cross_width.or_else(|| element.metrics.width());
    let natural = DeclaredSize::new(width, None);
    OwnBox::of(flex_ctx.context, element.node)
        .replaced_box(natural, natural, element.metrics.limits())
        .map_or_else(|| measured.natural_height(), ReplacedBox::height)
}

/// The input that measures a `column` item's content. A percentage basis of an
/// indefinite main size is the content's, so the declared `height` is left out
/// of it; a replaced box's content height comes from its resource instead.
fn measuring_input<M>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    cross_width: Option<Au>,
) -> BlockInput {
    let input = column_input(flex_ctx, cross_width);
    let basis = element.style().flex().basis();
    let sized_by_content = basis != Sizing::Auto && main_length(flex_ctx, element, basis).is_none();
    if sized_by_content && !element.node.is_replaced() {
        return input.without_declared_height();
    }
    input
}

/// The input a `column` item is laid out with, before its height is forced.
pub(super) fn column_input<M>(flex_ctx: FlexContext<'_, M>, width: Option<Au>) -> BlockInput {
    let input = BlockInput::new(flex_ctx.inner, flex_ctx.font_size);
    width.map_or(input, |width| input.with_forced_content_width(width))
}

/// The content width the container leaves an item with these edges.
const fn available_width<M>(flex_ctx: FlexContext<'_, M>, metrics: BoxMetrics) -> Au {
    let margin = metrics.edges().margin();
    flex_ctx
        .inner
        .width()
        .saturating_sub(margin.horizontal())
        .saturating_sub(metrics.inner_horizontal())
        .larger(Au::ZERO)
}

const fn resolved(axis: Axis, element: Element<'_>, basis: Au, bounds: Limits) -> ResolvedItem {
    let metrics = element.metrics;
    ResolvedItem {
        content: ItemContent::Box(element.id),
        flex: element.style().flex(),
        metrics,
        basis,
        bounds,
        around: axis
            .inner_main(metrics)
            .saturating_add(axis.margin_main(metrics.edges().margin())),
        cross_width: None,
        measured: None,
    }
}

/// CSS Flexbox L1 §9.2 step 3: a definite `flex-basis` wins; `auto` takes the
/// item's own main-size property, then the size of its content; a percentage
/// of an indefinite main size is the size of its content.
fn base_size<M>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    declared: Option<Au>,
    content: Au,
) -> Au {
    match element.style().flex().basis() {
        Sizing::Auto => declared.unwrap_or(content),
        basis => main_length(flex_ctx, element, basis).unwrap_or(content),
    }
}

/// The item's used minimum and maximum main sizes, from its declared `min` and
/// `max`.
fn bounds<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    (min, max): (Sizing, Sizing),
    declared: Option<Au>,
    content: Au,
) -> Result<Limits, CssError> {
    let max = main_length(flex_ctx, element, max);
    let automatic = max.map_or(content, |max| content.smaller(max));
    let min = minimum(flex_ctx, element, min, declared, automatic)?;
    Ok(Limits::new(min, max))
}

/// CSS Flexbox L1 §4.5: a declared `min-width` / `min-height`, else nothing
/// for a scroll container, else the content size capped by a declared size.
fn minimum<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    min: Sizing,
    declared: Option<Au>,
    content: Au,
) -> Result<Au, CssError> {
    if let Some(min) = main_length(flex_ctx, element, min) {
        return Ok(min);
    }
    let Some(parent) = element.node.parent() else {
        return Ok(Au::ZERO);
    };
    if is_scroll_container(element.node, flex_ctx.context.node(parent)?) {
        return Ok(Au::ZERO);
    }
    Ok(declared.map_or(content, |declared| content.smaller(declared)))
}

/// A main-axis length as a content size; `None` for `auto` and for a
/// percentage of an indefinite main size.
fn main_length<M>(
    flex_ctx: FlexContext<'_, M>,
    element: Element<'_>,
    sizing: Sizing,
) -> Option<Au> {
    let Sizing::Fixed(length) = sizing else {
        return None;
    };
    let reference = if length.is_percentage() {
        flex_ctx.main_available?
    } else {
        Au::ZERO
    };
    let declared = length.resolve_to_au(element.fonts, reference)?;
    if element.style().box_sizing() == BoxSizing::ContentBox {
        return Some(declared);
    }
    // A `border-box` size measures the border box (CSS Box Sizing L3 §5).
    Some(
        declared
            .saturating_sub(flex_ctx.axis.inner_main(element.metrics))
            .larger(Au::ZERO),
    )
}

/// The anonymous item around the text of `nodes`: a box with no edges and the
/// initial flex properties, which its text nodes carry, sized by its content.
fn text_item<M: TextMeasurer>(
    flex_ctx: FlexContext<'_, M>,
    nodes: Vec<SnapshotId>,
) -> Result<ResolvedItem, CssError> {
    let Some(first) = nodes.first().copied() else {
        return Err(CssError::unsupported(
            CssStage::Layout,
            "a flex text run holds no text".to_owned(),
        ));
    };
    let style = flex_ctx.context.node(first)?.style();
    let fonts = flex_ctx.context.fonts(flex_ctx.font_size);
    let metrics = box_model::resolve(style, fonts, flex_ctx.inner.width())?;
    let text = TextSequence::collect(flex_ctx.context, nodes, flex_ctx.font_size)?;
    let widths = text.widths();
    let mut cross_width = None;
    let (basis, floor) = if flex_ctx.axis.is_row() {
        (widths.max, widths.min)
    } else {
        let available = flex_ctx.inner.width();
        if !matches!(flex_ctx.align_items, AlignItems::Stretch) {
            cross_width = Some(available.larger(widths.min).smaller(widths.max));
        }
        let height = text.height_at(cross_width.unwrap_or(available));
        (height, height)
    };
    Ok(ResolvedItem {
        content: ItemContent::Text(Rc::new(text)),
        flex: style.flex(),
        metrics,
        basis,
        bounds: Limits::new(floor, None),
        around: Au::ZERO,
        cross_width,
        measured: None,
    })
}
