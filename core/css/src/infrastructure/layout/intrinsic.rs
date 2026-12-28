//! Intrinsic widths (CSS Sizing L3 §5): how wide a box's contents are when no
//! line wraps (max-content) and when every line wraps wherever it may
//! (min-content). Flex item sizing and shrink-to-fit read them (issue #441).
//!
//! Widths depend on the subtree alone, never on a containing block, so each
//! node is measured once and remembered. A [`WidthsFrame`] runs on the
//! [`driver`](super::driver)'s explicit stack and asks it for the widths of the
//! boxes inside it, so nesting never deepens the call stack (issue #167). A
//! percentage cannot be resolved against a width that is being computed: a
//! percentage `width` behaves as `auto` and percentage edges as zero.

use graphics::Au;

use crate::application::ports::TextMeasurer;
use crate::domain::computed::display::Display;
use crate::domain::computed::flex::{FlexFactor, FlexWrap};
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::computed::sizing::{BoxSizing, Sizing};
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::font_context::{ElementFontSize, FontContext};
use crate::domain::limits::{Limits, SizeLimits};
use crate::domain::replaced::DeclaredSize;
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::block::{Segment, segments_of};
use crate::infrastructure::layout::box_model::{self, BoxMetrics};
use crate::infrastructure::layout::context::{BlockInput, ContainingBlock, LayoutContext};
use crate::infrastructure::layout::driver::{Request, Step};
use crate::infrastructure::layout::flex_children::{FlexChild, flex_children};
use crate::infrastructure::layout::inline::{self, InlineFlow, TextSequence};
use crate::infrastructure::layout::replaced::OwnBox;

/// A box's intrinsic **content** widths, what surrounds them and the width its
/// author declared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Widths {
    content: Span,
    around: Au,
    declared: Option<Au>,
    /// A replaced box with a percentage `width`: it asks no min-content width
    /// of a container being sized (CSS Sizing 3 §5.2.1), and still is as wide
    /// as its resource.
    cyclic: bool,
    limits: Limits,
}

/// A min-content and a max-content width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub min: Au,
    pub max: Au,
}

impl Span {
    const fn exactly(width: Au) -> Self {
        Self {
            min: width,
            max: width,
        }
    }

    const fn larger(self, other: Self) -> Self {
        Self {
            min: self.min.larger(other.min),
            max: self.max.larger(other.max),
        }
    }

    const fn clamped(self, limits: Limits) -> Self {
        Self {
            min: limits.clamp(self.min),
            max: limits.clamp(self.max),
        }
    }

    const fn plus(self, width: Au) -> Self {
        Self {
            min: self.min.saturating_add(width),
            max: self.max.saturating_add(width),
        }
    }
}

impl Widths {
    /// The widths the box's contents need, whatever `width` it declares.
    pub const fn content(self) -> Span {
        self.content
    }

    /// The margin-box widths this box asks of its container, under its
    /// `min-width` / `max-width`.
    pub fn outer(self) -> Span {
        self.asked().clamped(self.limits).plus(self.around)
    }

    /// The content widths the box asks of a container that is being sized.
    fn asked(self) -> Span {
        let span = self.declared.map_or(self.content, Span::exactly);
        if !self.cyclic {
            return span;
        }
        Span {
            min: Au::ZERO,
            ..span
        }
    }

    /// The shrink-to-fit content width in `available` (CSS 2.1 §10.3.5).
    pub const fn fit(self, available: Au) -> Au {
        available.larger(self.content.min).smaller(self.content.max)
    }
}

/// One box being measured.
pub struct WidthsFrame {
    node: SnapshotId,
    font_size: Au,
    around: Au,
    declared: Option<Au>,
    limits: Limits,
    content: Span,
    cyclic: bool,
    work: Work,
}

/// What is left to measure.
enum Work {
    Nothing,
    Block {
        segments: std::vec::IntoIter<Segment>,
        /// The block child asked for and not yet measured.
        asked: Option<SnapshotId>,
        run: Option<Box<InlineFlow>>,
    },
    Flex(FlexWork),
}

struct FlexWork {
    children: std::vec::IntoIter<FlexChild>,
    asked: Option<SnapshotId>,
    combine: Combine,
    /// The space between two items side by side.
    gap: Au,
    /// Whether an item was added, so that the next one is set a gap apart.
    measured: bool,
}

/// How a flex container's items add up to its own widths (CSS Flexbox L1
/// §9.9.1).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Combine {
    /// A single-line row: the items sit side by side.
    Row,
    /// A wrapping row: side by side at best, one per line at worst.
    WrappingRow,
    /// A column: the items are stacked.
    Column,
}

impl WidthsFrame {
    pub fn open<M: TextMeasurer>(
        context: &LayoutContext<'_, M>,
        node_id: SnapshotId,
        parent_font_size: Au,
    ) -> Result<Self, CssError> {
        let node = context.node(node_id)?;
        let style = node.style();
        let font_size = box_model::font_size_of(style, context.fonts(parent_font_size));
        let metrics = box_model::resolve(style, context.fonts(font_size), Au::ZERO)?;
        let margin = metrics.edges().margin();
        let mut frame = Self {
            node: node_id,
            font_size,
            around: margin
                .horizontal()
                .saturating_add(metrics.inner_horizontal()),
            declared: definite_width(style, metrics),
            limits: box_model::width_limits(style, context.fonts(font_size), metrics.edges(), None),
            content: Span::default(),
            cyclic: false,
            work: Work::Nothing,
        };
        frame.plan(context, node, metrics)?;
        Ok(frame)
    }

    fn plan<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        node: &StyledNode,
        metrics: BoxMetrics,
    ) -> Result<(), CssError> {
        let style = node.style();
        if style.display().is_none() || node.is_foreign_descendant() {
            self.around = Au::ZERO;
            self.declared = None;
            self.limits = Limits::NONE;
            return Ok(());
        }
        let authored = DeclaredSize::new(self.declared, metrics.height());
        // Its content width is what the resource gives, at any declared height:
        // the declared width stays apart, so an automatic minimum is the
        // smaller of the two (CSS Flexbox L1 §4.5).
        let natural = DeclaredSize::new(None, metrics.height());
        let limits = SizeLimits {
            width: self.limits,
            height: metrics.limits().height,
        };
        let own = OwnBox::of(context, node);
        if let Some(replaced) = own.replaced_box(natural, authored, limits) {
            self.content = Span::exactly(replaced.width());
            self.cyclic = (self.declared.is_none() && !style.width().is_auto())
                || is_percentage(style.constraints().max_width());
            return Ok(());
        }
        self.work = if style.display() == Display::Flex {
            Work::Flex(FlexWork {
                children: flex_children(context, node)?.into_iter(),
                asked: None,
                combine: combine_of(style),
                gap: column_gap(style, context.fonts(self.font_size)),
                measured: false,
            })
        } else {
            Work::Block {
                segments: segments_of(context, node)?.into_iter(),
                asked: None,
                run: None,
            }
        };
        Ok(())
    }

    /// Measures until a box inside is needed, or remembers this box's widths.
    pub fn resume<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
    ) -> Result<Step<()>, CssError> {
        let request = match &mut self.work {
            Work::Nothing => None,
            Work::Block {
                segments,
                asked,
                run,
            } => measure_block(
                context,
                self.font_size,
                &mut self.content,
                segments,
                asked,
                run,
            )?,
            Work::Flex(flex) => flex.measure(context, self.font_size, &mut self.content)?,
        };
        if let Some(request) = request {
            return Ok(Step::Need(request));
        }
        context.remember_widths(
            self.node,
            Widths {
                content: self.content,
                around: self.around,
                declared: self.declared,
                cyclic: self.cyclic,
                limits: self.limits,
            },
        );
        Ok(Step::Done(()))
    }
}

/// A block container is as wide as its widest child or line.
fn measure_block<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    font_size: Au,
    widest: &mut Span,
    segments: &mut std::vec::IntoIter<Segment>,
    asked: &mut Option<SnapshotId>,
    run: &mut Option<Box<InlineFlow>>,
) -> Result<Option<Request>, CssError> {
    loop {
        if let Some(flow) = run.as_mut() {
            match flow.measure(context)? {
                Step::Need(request) => return Ok(Some(request)),
                Step::Done(lines) => *widest = widest.larger(lines),
            }
            *run = None;
        }
        if let Some(child) = *asked {
            let Some(widths) = context.widths(child) else {
                return Ok(Some(Request::Widths(child, font_size)));
            };
            *widest = widest.larger(widths.outer());
            *asked = None;
        }
        match segments.next() {
            None => return Ok(None),
            Some(Segment::Block(child)) => *asked = Some(child),
            Some(Segment::Inline(items)) => {
                let containing = ContainingBlock::new(Au::ZERO, None);
                let input = BlockInput::new(containing, font_size);
                *run = Some(Box::new(InlineFlow::new(items, input, TextAlign::Left)));
            }
            Some(Segment::OwnText(node)) => {
                *widest = widest.larger(inline::own_text_widths(context, node, font_size)?);
            }
        }
    }
}

impl FlexWork {
    fn measure<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        font_size: Au,
        widest: &mut Span,
    ) -> Result<Option<Request>, CssError> {
        loop {
            if let Some(child) = self.asked {
                let Some(widths) = context.widths(child) else {
                    return Ok(Some(Request::Widths(child, font_size)));
                };
                let style = context.node(child)?.style();
                self.add(
                    widest,
                    contribution(self.combine, style, context.fonts(font_size), widths)?,
                );
                self.asked = None;
            }
            match self.children.next() {
                None => return Ok(None),
                Some(FlexChild::Box(child)) => self.asked = Some(child),
                Some(FlexChild::Text(nodes)) => {
                    let text = TextSequence::collect(context, nodes, font_size)?;
                    self.add(widest, text.widths());
                }
            }
        }
    }

    fn add(&mut self, widest: &mut Span, item: Span) {
        let gap = if self.measured { self.gap } else { Au::ZERO };
        self.measured = true;
        let side_by_side = |total: Au, width: Au| total.saturating_add(gap).saturating_add(width);
        match self.combine {
            Combine::Row => {
                widest.min = side_by_side(widest.min, item.min);
                widest.max = side_by_side(widest.max, item.max);
            }
            Combine::WrappingRow => {
                widest.min = widest.min.larger(item.min);
                widest.max = side_by_side(widest.max, item.max);
            }
            Combine::Column => *widest = widest.larger(item),
        }
    }
}

/// What one item asks of its flex container. In a row, a definite `flex-basis`
/// caps an item that cannot grow and holds up one that cannot shrink, and
/// `min-width` / `max-width` clamp the result.
fn contribution(
    combine: Combine,
    style: &ComputedStyle,
    inherited: FontContext,
    widths: Widths,
) -> Result<Span, CssError> {
    if combine == Combine::Column {
        return Ok(widths.outer());
    }
    let size = box_model::font_size_of(style, inherited);
    let fonts = FontContext::new(ElementFontSize::new(size), inherited.root());
    let metrics = box_model::resolve(style, fonts, Au::ZERO)?;
    let mut inner = widths.asked();
    let flex = style.flex();
    if let Some(basis) = definite_length(flex.basis(), style, metrics, fonts) {
        if flex.shrink() == FlexFactor::ZERO {
            inner = inner.larger(Span::exactly(basis));
        }
        if flex.grow() == FlexFactor::ZERO {
            inner.max = inner.max.smaller(basis.larger(inner.min));
        }
    }
    Ok(inner.clamped(widths.limits).plus(widths.around))
}

/// A non-percentage horizontal size as a content width.
fn definite_length(
    sizing: Sizing,
    style: &ComputedStyle,
    metrics: BoxMetrics,
    fonts: FontContext,
) -> Option<Au> {
    let Sizing::Fixed(length) = sizing else {
        return None;
    };
    if length.is_percentage() {
        return None;
    }
    let declared = length.resolve_to_au(fonts, Au::ZERO)?;
    if style.box_sizing() == BoxSizing::ContentBox {
        return Some(declared);
    }
    Some(
        declared
            .saturating_sub(metrics.inner_horizontal())
            .larger(Au::ZERO),
    )
}

/// The declared content width, unless it is a percentage.
fn definite_width(style: &ComputedStyle, metrics: BoxMetrics) -> Option<Au> {
    metrics.width().filter(|_| !is_percentage(style.width()))
}

const fn is_percentage(sizing: Sizing) -> bool {
    matches!(sizing, Sizing::Fixed(length) if length.is_percentage())
}

/// A percentage gap cannot resolve against a width being computed.
fn column_gap(style: &ComputedStyle, fonts: FontContext) -> Au {
    let gap = style.grid().column_gap();
    if gap.is_percentage() {
        return Au::ZERO;
    }
    gap.resolve_to_au(fonts, Au::ZERO)
        .unwrap_or(Au::ZERO)
        .larger(Au::ZERO)
}

fn combine_of(style: &ComputedStyle) -> Combine {
    let flex = style.flex();
    if !flex.direction().is_horizontal() {
        return Combine::Column;
    }
    if flex.wrap() == FlexWrap::NoWrap {
        return Combine::Row;
    }
    Combine::WrappingRow
}
