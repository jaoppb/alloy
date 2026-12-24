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
use crate::infrastructure::layout::block::BoxFrame;
use crate::infrastructure::layout::box_model;
use crate::infrastructure::layout::context::{
    BlockInput, BlockResult, ContainingHeight, FittedWidth, ItemKey, LayoutContext,
};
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
}

/// What resuming a frame produced.
pub enum Step<T> {
    Need(Request),
    Done(T),
}

enum Frame<'tree, M> {
    Box(Box<BoxFrame<'tree, M>>, Option<ItemKey>),
    Fit(FitFrame),
}

impl<'tree, M: TextMeasurer> Frame<'tree, M> {
    fn resume(
        &mut self,
        context: &'tree LayoutContext<'tree, M>,
        answer: Option<BlockResult>,
    ) -> Result<Step<BlockResult>, CssError> {
        match self {
            Self::Box(frame, _) => frame.resume(context, answer),
            Self::Fit(frame) => Ok(frame.resume(context, answer)),
        }
    }

    fn remember(&self, context: &LayoutContext<'_, M>, result: &BlockResult) {
        if let Self::Box(_, Some(key)) = self {
            context.remember_item(*key, result);
        }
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
                close(context, &mut frames, &result);
                Some(result)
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
    }
}

fn close<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    frames: &mut Frames<'_, M>,
    result: &BlockResult,
) {
    if let Some(frame) = frames.pop() {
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

/// Lays an atomic inline-level box out for a line: an `inline-block`, or a
/// replaced element with `display: inline` (CSS 2.1 §9.2.2).
///
/// An explicit `width` is used as-is. An `auto` width is shrink-to-fit
/// (CSS 2.1 §10.3.9), approximated in two passes: lay the box out at the
/// available width, measure the span its contents actually used, and lay it out
/// again at that span. Block-level descendants with an `auto` width fill
/// whatever they are given, so a box containing one stays at the available
/// width — the missing intrinsic-sizing pass `flex.rs` also declares.
///
/// The measured width is remembered per node ([`LayoutContext::remembered_fit`])
/// and so is each laid-out box: without that, every nesting level would lay its
/// whole subtree out twice and `n` nested inline-blocks would cost `2^n`
/// layouts.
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
    let available = available_content_width(style, input)?;
    if let Some(fitted) = context.remembered_fit(node_id, available) {
        let input = input.with_forced_content_width(fitted);
        return open_remembered(context, frames, node_id, input);
    }
    frames.push(Frame::Fit(FitFrame {
        node: node_id,
        input,
        available,
        stage: Fitting::Unmeasured,
    }));
    Ok(None)
}

/// The content width an `auto`-width box would get from its containing block.
fn available_content_width(style: &ComputedStyle, input: BlockInput) -> Result<Au, CssError> {
    let font_size = box_model::font_size_of(style, input.parent_font_size());
    let metrics = box_model::resolve(style, font_size, input.containing_width())?;
    Ok(metrics.content_width_within(input.containing_width()))
}

/// Shrink-to-fit in progress: the measuring pass, then the pass at the fitted
/// width.
struct FitFrame {
    node: SnapshotId,
    input: BlockInput,
    available: Au,
    stage: Fitting,
}

#[derive(Clone, Copy)]
enum Fitting {
    Unmeasured,
    Measuring,
    Fitted,
}

impl FitFrame {
    fn resume<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        answer: Option<BlockResult>,
    ) -> Step<BlockResult> {
        let Some(result) = answer else {
            self.stage = Fitting::Measuring;
            return Step::Need(Request::Remembered(self.node, self.input));
        };
        if matches!(self.stage, Fitting::Fitted) {
            return Step::Done(result);
        }
        self.refit(context, result)
    }

    /// The measured box is the final one when its contents already need the
    /// whole available width.
    fn refit<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        measured: BlockResult,
    ) -> Step<BlockResult> {
        let fitted = measured.fitted_content_width();
        context.remember_fit(self.node, FittedWidth::new(self.available, fitted));
        if fitted == self.available {
            return Step::Done(measured);
        }
        self.stage = Fitting::Fitted;
        let input = self.input.with_forced_content_width(fitted);
        Step::Need(Request::Remembered(self.node, input))
    }
}
