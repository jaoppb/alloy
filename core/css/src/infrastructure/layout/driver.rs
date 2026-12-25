//! The one loop that lays boxes out, over an explicit stack (issue #167).
//!
//! `display: inline` is the initial value, so a page nests as deeply as its
//! author likes, and a stack overflow aborts the process without a chance to
//! trap it. No formatting context therefore calls into another: each is a
//! frame that runs until it needs a box laid out, answers [`Step::Need`], and
//! is resumed with that box's [`BlockResult`]. Nesting costs heap, never
//! stack, and there is no depth limit.

use graphics::Au;

use crate::application::ports::TextMeasurer;
use crate::domain::computed::position::PositionType;
use crate::domain::computed::sizing::Sizing;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::{CssError, CssStage};
use crate::domain::limits::Limits;
use crate::infrastructure::layout::block::BoxFrame;
use crate::infrastructure::layout::box_model::{self, BoxMetrics};
use crate::infrastructure::layout::context::{
    BlockInput, BlockResult, ContainingHeight, ItemKey, LayoutContext,
};
use crate::infrastructure::layout::intrinsic::WidthsFrame;
use crate::infrastructure::layout::replaced::OwnBox;

/// A box a frame needs laid out before it can go on.
#[derive(Clone, Copy)]
pub enum Request {
    /// A block-level box in normal flow.
    Box(SnapshotId, BlockInput),
    /// A box an ancestor may ask for again with the same input — a flex item —
    /// so its result is remembered (issue #165).
    Remembered(SnapshotId, BlockInput),
    /// An atomic inline, shrink-to-fit when its `width` is `auto`.
    InlineBlock(SnapshotId, BlockInput),
    /// The intrinsic widths of a box whose parent is set at the given font
    /// size. The answer is [`LayoutContext::widths`], not a laid-out box, so
    /// the asking frame is resumed with none.
    Widths(SnapshotId, Au),
}

/// What resuming a frame produced.
pub enum Step<T> {
    Need(Request),
    Done(T),
}

enum Frame<'tree, M> {
    Box(Box<BoxFrame<'tree, M>>, Option<ItemKey>),
    Fit(FitFrame),
    Widths(Box<WidthsFrame>),
}

impl<'tree, M: TextMeasurer> Frame<'tree, M> {
    fn resume(
        &mut self,
        context: &'tree LayoutContext<'tree, M>,
        answer: Option<BlockResult>,
    ) -> Result<Step<Option<BlockResult>>, CssError> {
        match self {
            Self::Box(frame, _) => Ok(answered(frame.resume(context, answer)?)),
            Self::Fit(frame) => Ok(answered(frame.resume(context, answer))),
            Self::Widths(frame) => Ok(match frame.resume(context)? {
                Step::Need(request) => Step::Need(request),
                Step::Done(()) => Step::Done(None),
            }),
        }
    }

    fn remember(&self, context: &LayoutContext<'_, M>, result: &BlockResult) {
        if let Self::Box(_, Some(key)) = self {
            context.remember_item(*key, result);
        }
    }
}

fn answered(step: Step<BlockResult>) -> Step<Option<BlockResult>> {
    match step {
        Step::Need(request) => Step::Need(request),
        Step::Done(result) => Step::Done(Some(result)),
    }
}

type Frames<'tree, M> = Vec<Frame<'tree, M>>;

/// Lays out the box `request` asks for, and everything inside it.
pub fn run<'tree, M: TextMeasurer>(
    context: &'tree LayoutContext<'tree, M>,
    request: Request,
) -> Result<BlockResult, CssError> {
    let mut frames = Frames::new();
    let mut answer = open(context, &mut frames, request)?;
    while let Some(frame) = frames.last_mut() {
        answer = match frame.resume(context, answer.take())? {
            Step::Need(request) => open(context, &mut frames, request)?,
            Step::Done(result) => {
                close(context, &mut frames, result.as_ref());
                result
            }
        };
    }
    answer
        .ok_or_else(|| CssError::unsupported(CssStage::Layout, "layout produced no box".to_owned()))
}

/// Pushes the frame that answers `request`, or answers it from memory.
fn open<'tree, M: TextMeasurer>(
    context: &'tree LayoutContext<'tree, M>,
    frames: &mut Frames<'tree, M>,
    request: Request,
) -> Result<Option<BlockResult>, CssError> {
    match request {
        Request::Box(node, input) => push_box(context, frames, node, input, None),
        Request::Remembered(node, input) => open_remembered(context, frames, node, input),
        Request::InlineBlock(node, input) => open_inline_block(context, frames, node, input),
        Request::Widths(node, font_size) => open_widths(context, frames, node, font_size),
    }
}

fn close<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    frames: &mut Frames<'_, M>,
    result: Option<&BlockResult>,
) {
    let frame = frames.pop();
    if let Some((frame, result)) = frame.zip(result) {
        frame.remember(context, result);
    }
}

fn push_box<'tree, M: TextMeasurer>(
    context: &'tree LayoutContext<'tree, M>,
    frames: &mut Frames<'tree, M>,
    node: SnapshotId,
    input: BlockInput,
    key: Option<ItemKey>,
) -> Result<Option<BlockResult>, CssError> {
    let frame = BoxFrame::open(context, node, input)?;
    frames.push(Frame::Box(Box::new(frame), key));
    Ok(None)
}

fn open_remembered<'tree, M: TextMeasurer>(
    context: &'tree LayoutContext<'tree, M>,
    frames: &mut Frames<'tree, M>,
    node: SnapshotId,
    input: BlockInput,
) -> Result<Option<BlockResult>, CssError> {
    let height = if has_percentage_offset(context.node(node)?.style()) {
        ContainingHeight::Read
    } else {
        ContainingHeight::Ignored
    };
    let key = ItemKey::new(node, input, height);
    if let Some(result) = context.remembered_item(key) {
        return Ok(Some(result));
    }
    push_box(context, frames, node, input, Some(key))
}

/// Whether `style` offsets its box by a share of the containing block's height.
pub fn has_percentage_offset(style: &ComputedStyle) -> bool {
    let position = style.position();
    if position.position() != PositionType::Relative {
        return false;
    }
    [position.top(), position.bottom()]
        .into_iter()
        .any(|inset| matches!(inset, Sizing::Fixed(length) if length.is_percentage()))
}

fn open_widths<'tree, M: TextMeasurer>(
    context: &'tree LayoutContext<'tree, M>,
    frames: &mut Frames<'tree, M>,
    node: SnapshotId,
    parent_font_size: Au,
) -> Result<Option<BlockResult>, CssError> {
    if context.widths(node).is_none() {
        let frame = WidthsFrame::open(context, node, parent_font_size)?;
        frames.push(Frame::Widths(Box::new(frame)));
    }
    Ok(None)
}

/// Lays an atomic inline-level box out for a line: an `inline-block`, or a
/// replaced element with `display: inline` (CSS 2.1 §9.2.2).
///
/// An explicit `width` is used as-is. An `auto` width is shrink-to-fit
/// (CSS 2.1 §10.3.9) from the box's intrinsic widths.
fn open_inline_block<'tree, M: TextMeasurer>(
    context: &'tree LayoutContext<'tree, M>,
    frames: &mut Frames<'tree, M>,
    node_id: SnapshotId,
    input: BlockInput,
) -> Result<Option<BlockResult>, CssError> {
    let node = context.node(node_id)?;
    let style = node.style();
    if style.width() != Sizing::Auto || OwnBox::of(context, node).sizes_itself() {
        return open_remembered(context, frames, node_id, input);
    }
    let metrics = metrics_in(context, style, input)?;
    frames.push(Frame::Fit(FitFrame {
        node: node_id,
        input,
        available: metrics.unclamped_width_within(input.containing_width()),
        limits: metrics.limits().width,
    }));
    Ok(None)
}

/// The box of an atomic inline inside its containing block.
fn metrics_in<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    style: &ComputedStyle,
    input: BlockInput,
) -> Result<BoxMetrics, CssError> {
    let font_size = box_model::font_size_of(style, context.fonts(input.parent_font_size()));
    box_model::resolve(style, context.fonts(font_size), input.containing_width())
}

/// Shrink-to-fit in progress: the widths, then the layout at the fitted one.
struct FitFrame {
    node: SnapshotId,
    input: BlockInput,
    available: Au,
    limits: Limits,
}

impl FitFrame {
    fn resume<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
        answer: Option<BlockResult>,
    ) -> Step<BlockResult> {
        if let Some(result) = answer {
            return Step::Done(result);
        }
        let Some(widths) = context.widths(self.node) else {
            return Step::Need(Request::Widths(self.node, self.input.parent_font_size()));
        };
        let fitted = self.limits.clamp(widths.fit(self.available));
        let input = self.input.with_forced_content_width(fitted);
        Step::Need(Request::Remembered(self.node, input))
    }
}
