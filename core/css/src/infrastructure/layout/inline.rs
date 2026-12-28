//! The inline formatting context (v0.5 B4, step 2).
//!
//! A run of inline-level boxes becomes a stack of **line boxes**: its text is
//! white-space-processed as a whole (CSS Text L3 §4.1.1), cut at its Unicode
//! break opportunities, measured **through the [`crate::TextMeasurer`] port** — no
//! font type is named here — filled greedily into lines, and each line is then
//! aligned by `text-align` (CSS Text L3 §7.3).
//!
//! An `inline-block` descendant, or a replaced element with `display: inline`
//! (CSS 2.1 §9.2.2, issue #83), is an **atomic inline** (CSS 2.1 §9.2.4): it is
//! laid out as its own block container by the
//! [`driver`](super::driver), then sits on a line as one unbreakable piece
//! the size of its margin box, its baseline on its bottom margin edge (the
//! CSS 2.1 §10.8.1 rule for an inline-block without in-flow line boxes, applied
//! to every inline-block here). A `display: none` descendant contributes
//! nothing.
//!
//! An inline box with no content of its own (`<a name="x"></a>`) is a **mark**:
//! a zero-size piece that takes no room, breaks no line and adds no height, so
//! it has a position (a section link's target, #371) and nothing else moves.
//!
//! An inline box or a text node gets one fragment per line it touches, and a
//! text fragment carries the text on its line (`inline/emit.rs`, #134). Inline boxes
//! carry no border or padding of their own (MANIFEST, "Inline formatting
//! simplifications").

use std::collections::BTreeMap;

use graphics::Au;

use crate::application::ports::TextMeasurer;
use crate::domain::computed::inline_style::TextAlign;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::list_marker::MarkerKind;
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::box_model;
use crate::infrastructure::layout::context::{BlockInput, BlockResult, ContentFlow, LayoutContext};
use crate::infrastructure::layout::driver::{Request, Step};
use crate::infrastructure::layout::intrinsic::Span;
use crate::infrastructure::layout::marker::shape_atom;

/// A run of inline-level nodes being laid out inside the containing block
/// `input` describes — the content box of the block container the run belongs
/// to. `input` is what a child of that container is laid out with: an atomic
/// inline in the run is laid out against it.
///
/// An item split by block-level descendants contributes only its stretch
/// between them (CSS 2.1 §9.2.1.1, `inline/split.rs`); its inline boxes then get
/// fragments only on the lines that stretch fills.
pub struct InlineFlow {
    items: Vec<InlineItem>,
    started: usize,
    /// The nodes of the current item still to walk, the next one last.
    pending: Vec<Pending>,
    input: BlockInput,
    align: TextAlign,
    run: Run,
    /// The atomic inline asked for and not yet answered.
    asked: Option<(SnapshotId, Option<Extent>)>,
    /// The boxes holding the node being walked, the run's container first.
    path: Vec<SnapshotId>,
    /// How high up `path` the walk has been since the last content: what that
    /// content and the next share ends there.
    shared_depth: usize,
}

/// One node still to walk: what it is laid out with, and what the inline boxes
/// around it ask of their lines' height.
#[derive(Clone, Copy)]
struct Pending {
    node: SnapshotId,
    input: BlockInput,
    around: Option<Extent>,
    /// How many boxes hold the node, the run's container included.
    depth: usize,
}

impl InlineFlow {
    pub const fn new(items: Vec<InlineItem>, input: BlockInput, align: TextAlign) -> Self {
        Self {
            items,
            started: 0,
            pending: Vec::new(),
            input,
            align,
            run: Run::new(),
            asked: None,
            path: Vec::new(),
            shared_depth: 0,
        }
    }

    /// Records that the walk reached `pending`, a child of `parent`.
    fn reach(&mut self, pending: Pending, parent: Option<SnapshotId>) {
        // Every item is a child of the run's container.
        if self.path.is_empty() {
            self.path.extend(parent);
        }
        self.path.truncate(pending.depth);
        self.shared_depth = self.shared_depth.min(pending.depth);
        self.path.push(pending.node);
    }

    /// The rules of the nearest element holding both the content being added
    /// and the content before it; content is then behind the walk.
    fn take_shared<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
    ) -> Result<Rules, CssError> {
        let index = self.shared_depth.saturating_sub(1);
        self.shared_depth = usize::MAX;
        let Some(&shared) = self.path.get(index) else {
            return Ok(Rules::of(&ComputedStyle::initial()));
        };
        Ok(Rules::of(context.node(shared)?.style()))
    }

    /// Walks the run until it meets an atomic inline to be laid out, or ends.
    pub fn resume<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        answer: Option<BlockResult>,
    ) -> Result<Step<ContentFlow>, CssError> {
        if let (Some((node_id, around)), Some(result)) = (self.asked.take(), answer) {
            let shared = self.take_shared(context)?;
            push_atom(
                context.node(node_id)?,
                result,
                around,
                shared,
                &mut self.run,
            );
        }
        loop {
            let Some(pending) = self.pending.pop() else {
                if self.start_next_item() {
                    continue;
                }
                return self.finish(context).map(Step::Done);
            };
            if let Some(input) = collect(context, pending, self)? {
                self.asked = Some((pending.node, pending.around));
                return Ok(Step::Need(Request::InlineBlock(pending.node, input)));
            }
        }
    }

    /// Walks the run for its intrinsic widths instead of laying it out: an
    /// atomic inline is as wide as its own widths, which are asked for.
    pub fn measure<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
    ) -> Result<Step<Span>, CssError> {
        loop {
            let Some(pending) = self.pending.pop() else {
                if self.start_next_item() {
                    continue;
                }
                let pieces = pieces_of(context, &self.run.entries)?;
                return Ok(Step::Done(run_widths(&pieces, &self.run.narrow)));
            };
            if let Some(input) = collect(context, pending, self)? {
                let node_id = pending.node;
                let Some(widths) = context.widths(node_id) else {
                    self.pending.push(pending);
                    let font_size = input.parent_font_size();
                    return Ok(Step::Need(Request::Widths(node_id, font_size)));
                };
                let shared = self.take_shared(context)?;
                let node = context.node(node_id)?;
                push_measured_atom(node, widths.outer(), shared, &mut self.run);
            }
        }
    }

    fn start_next_item(&mut self) -> bool {
        let Some(item) = self.items.get(self.started).copied() else {
            return false;
        };
        self.started = self.started.saturating_add(1);
        self.run.walk = item.walk();
        self.pending.push(Pending {
            node: item.node(),
            input: self.input,
            around: None,
            depth: 1,
        });
        true
    }

    fn finish<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
    ) -> Result<ContentFlow, CssError> {
        let run = core::mem::replace(&mut self.run, Run::new());
        let strut = self.strut(context)?;
        let width = self.input.containing_width();
        let pieces = pieces_of(context, &run.entries)?;
        let container = self.container(context)?;
        let ellipsis = match container {
            Some(container) => Ellipsis::of(context, container, self.input.parent_font_size())?,
            None => None,
        };
        let placements = place_run(&pieces, width, self.align, strut, ellipsis.as_ref());
        let marks_only = placements.holds_marks_only();
        let mut emitter = Emitter::new(context, &placements, run.atoms);
        if let Some(container) = container {
            emitter.emit_ellipses(context.node(container)?, &placements.ellipses);
        }
        for item in &self.items {
            emitter.emit_node(item.node())?;
        }
        if marks_only {
            return Ok(ContentFlow::marks(emitter.finish()));
        }
        Ok(ContentFlow::new(placements.height, emitter.finish())
            .with_first_baseline(placements.first_baseline()))
    }

    /// The block container the run belongs to: the parent of its items.
    fn container<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
    ) -> Result<Option<SnapshotId>, CssError> {
        let Some(item) = self.items.first() else {
            return Ok(None);
        };
        Ok(context.node(item.node())?.parent())
    }

    /// The strut of the block container the run belongs to.
    fn strut<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
    ) -> Result<Option<Extent>, CssError> {
        let Some(container) = self.container(context)? else {
            return Ok(None);
        };
        let style = context.node(container)?.style();
        let setting = Setting::of(context, style, self.input.parent_font_size(), None);
        setting.strut(context, container).map(Some)
    }
}

/// Lays the text a childless node carries itself (an `<input>`'s synthesized
/// label) out as its container's only line content. The node *is* the container here, so its own display —
/// `inline-block` for an `<input>` — is not consulted again, and the font size
/// `input` carries is already the node's own.
pub fn layout_own_text<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    input: BlockInput,
    align: TextAlign,
) -> Result<ContentFlow, CssError> {
    let styled = context.node(node_id)?;
    let setting = Setting::of(context, styled.style(), input.parent_font_size(), None);
    let strut = setting.strut(context, node_id)?;
    let pieces = own_pieces(context, styled, setting)?;
    let ellipsis = Ellipsis::of(context, node_id, input.parent_font_size())?;
    let width = input.containing_width();
    let placements = place_run(&pieces, width, align, Some(strut), ellipsis.as_ref());
    let mut emitter = Emitter::new(context, &placements, Atoms::new());
    emitter.emit_ellipses(styled, &placements.ellipses);
    emitter.emit_box(styled)?;
    Ok(ContentFlow::new(placements.height, emitter.finish())
        .with_first_baseline(placements.first_baseline()))
}

/// What the font of `node` asks of a line holding nothing else.
pub struct LineReach {
    pub above: Au,
    pub height: Au,
}

/// The line a node with no text would sit on by itself.
pub fn line_of<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    font_size: Au,
) -> Result<LineReach, CssError> {
    let styled = context.node(node_id)?;
    let setting = Setting::of(context, styled.style(), font_size, None);
    let extent = setting.strut(context, node_id)?;
    Ok(LineReach {
        above: extent.above(),
        height: extent.height(),
    })
}

fn place_run(
    pieces: &[Piece],
    content_width: Au,
    align: TextAlign,
    strut: Option<Extent>,
    ellipsis: Option<&Ellipsis>,
) -> Placements {
    let mut lines = fill_lines(pieces, content_width);
    if let Some(ellipsis) = ellipsis {
        ellipsis.cut(&mut lines, content_width);
    }
    place(&lines, content_width, align, strut, ellipsis)
}

// ---- collection and white-space processing --------------------------------

/// What collecting a run produced: its content in document order, and the
/// laid-out atomic inlines some of it stands for; with where the walk of the
/// item being collected stands against that item's stretch.
struct Run {
    entries: Vec<Entry>,
    atoms: Atoms,
    walk: Walk,
    /// The min-content width of each atomic inline, when measuring.
    narrow: BTreeMap<SnapshotId, Au>,
}

impl Run {
    const fn new() -> Self {
        Self {
            entries: Vec::new(),
            atoms: Atoms::new(),
            walk: Walk::unbounded(),
            narrow: BTreeMap::new(),
        }
    }
}

/// The laid-out atomic inlines of one run, keyed by node — a node is an atom
/// at most once in a tree, and emission looks each one up by id.
struct Atoms {
    results: BTreeMap<SnapshotId, BlockResult>,
}

impl Atoms {
    const fn new() -> Self {
        Self {
            results: BTreeMap::new(),
        }
    }

    fn insert(&mut self, node: SnapshotId, result: BlockResult) {
        self.results.insert(node, result);
    }

    fn take(&mut self, node: SnapshotId) -> Option<BlockResult> {
        self.results.remove(&node)
    }
}

/// Visits one inline-level node, appending its content; its children are
/// queued, so the run is walked in document order. An inline box contributes
/// nothing itself; its descendants do. An atomic inline contributes one entry
/// for its whole box — its input is returned, for the caller to have it laid
/// out — and a `display: none` node contributes nothing at all. A block-level
/// descendant is never walked into: it only moves the walk across the item's
/// stretch, and only content inside that stretch is kept.
fn collect<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    pending: Pending,
    flow: &mut InlineFlow,
) -> Result<Option<BlockInput>, CssError> {
    let Pending {
        node: node_id,
        input,
        around,
        depth,
    } = pending;
    let styled = context.node(node_id)?;
    if styled.is_foreign_descendant() || flow.run.walk.is_done() {
        return Ok(None);
    }
    let style = styled.style();
    let display = style.display();
    if display.is_none() {
        return Ok(None);
    }
    if !display.is_inline_level() {
        flow.run.walk.cross(node_id);
        return Ok(None);
    }
    flow.reach(pending, styled.parent());
    if let Some(MarkerKind::Shape(shape)) = styled.marker() {
        if flow.run.walk.takes_content() {
            let font_size = input.parent_font_size();
            let shared = flow.take_shared(context)?;
            let atom = shape_atom(node_id, shape, font_size);
            push_atom(styled, atom, around, shared, &mut flow.run);
        }
        return Ok(None);
    }
    if styled.is_atomic_inline() {
        return Ok(flow.run.walk.takes_content().then_some(input));
    }
    let font_size = box_model::font_size_of(style, context.fonts(input.parent_font_size()));
    let setting = Setting::of(context, style, font_size, around);
    if styled.role().is_break_opportunity() {
        if flow.run.walk.takes_content() {
            flow.run.entries.push(Entry::Opportunity(mark(styled)));
        }
        return Ok(None);
    }
    if styled.role().is_line_break() {
        if flow.run.walk.takes_content() {
            flow.run.entries.push(Entry::Break(node_id, setting));
        }
        return Ok(None);
    }
    if styled.text().is_none() {
        let around = collect_box(context, styled, &setting, &mut flow.run)?;
        let input = input.with_parent_font_size(font_size);
        queue_children(styled, input, around, depth, flow);
        return Ok(None);
    }
    if !flow.run.walk.takes_content() {
        return Ok(None);
    }
    let shared = flow.take_shared(context)?;
    let entry = text_entry(styled, setting, shared);
    flow.run.entries.push(entry);
    Ok(None)
}

const fn text_entry(styled: &StyledNode, setting: Setting, shared: Rules) -> Entry {
    let style = styled.style();
    Entry::Text(TextEntry {
        node: styled.node(),
        setting,
        white_space: style.white_space(),
        transform: style.text_advance().text_transform(),
        language: styled.language(),
        rules: Rules::of(style),
        shared,
    })
}

/// The measured pieces of the text `styled` holds itself.
fn own_pieces<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
    setting: Setting,
) -> Result<Vec<Piece>, CssError> {
    let shared = Rules::of(styled.style());
    pieces_of(context, &[text_entry(styled, setting, shared)])
}

/// An inline box itself: a mark when it holds nothing, else what its content
/// inherits from it — its own font and `line-height` on top of the boxes
/// around it.
fn collect_box<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
    setting: &Setting,
    run: &mut Run,
) -> Result<Option<Extent>, CssError> {
    if has_content(context, styled)? {
        return setting.strut(context, styled.node()).map(Some);
    }
    if run.walk.takes_content() {
        run.entries.push(Entry::Mark(mark(styled)));
    }
    Ok(None)
}

/// Whether an inline box holds an element or some text that does not collapse.
fn has_content<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
) -> Result<bool, CssError> {
    for child in styled.children().iter() {
        let node = context.node(child)?;
        let preserves = !node.style().white_space().collapses_spaces();
        let shows = node.text().is_none_or(|run| {
            let text = run.as_str();
            preserves && !text.is_empty() || !text.chars().all(is_collapsible)
        });
        if shows {
            return Ok(true);
        }
    }
    Ok(false)
}

fn mark(styled: &StyledNode) -> Piece {
    Piece::blank(styled.node(), PieceKind::Mark, Metrics::ZERO)
}

fn queue_children(
    styled: &StyledNode,
    input: BlockInput,
    around: Option<Extent>,
    depth: usize,
    flow: &mut InlineFlow,
) {
    let children = styled.children().iter().map(|node| Pending {
        node,
        input,
        around,
        depth: depth.saturating_add(1),
    });
    push_reversed(&mut flow.pending, children);
}

/// Keeps a laid-out atomic inline as one piece its margin box wide and tall,
/// with its baseline on its bottom margin edge.
fn push_atom(
    styled: &StyledNode,
    result: BlockResult,
    around: Option<Extent>,
    shared: Rules,
    run: &mut Run,
) {
    let node_id = styled.node();
    let metrics = Metrics::on_baseline(result.outer_width(), result.outer_height());
    let line = Extent::on_baseline(result.outer_height()).holding(around);
    let piece = Piece::blank(node_id, PieceKind::Atomic, metrics);
    run.entries.push(Entry::Atom(piece.reaching(line), shared));
    run.atoms.insert(node_id, result);
}

/// An atomic inline measured but not laid out: its piece is as wide as its
/// max-content margin box.
fn push_measured_atom(styled: &StyledNode, widths: Span, shared: Rules, run: &mut Run) {
    let node = styled.node();
    run.narrow.insert(node, widths.min);
    let metrics = Metrics::on_baseline(widths.max, Au::ZERO);
    let piece = Piece::blank(node, PieceKind::Atomic, metrics);
    run.entries.push(Entry::Atom(piece, shared));
}

/// The widest line of `pieces` when none has to wrap, and when every one wraps
/// wherever it may, with each atomic inline at its `narrow` width.
fn run_widths(pieces: &[Piece], narrow: &BTreeMap<SnapshotId, Au>) -> Span {
    let narrowed: Vec<Piece> = pieces
        .iter()
        .map(|piece| {
            let mut piece = piece.clone();
            if let Some(width) = narrow.get(&piece.node) {
                piece.metrics = Metrics::on_baseline(*width, Au::ZERO);
            }
            piece.join = match piece.join {
                Join::Emergency {
                    in_min_content: true,
                } => Join::Soft,
                Join::Emergency {
                    in_min_content: false,
                } => Join::Held,
                other => other,
            };
            piece
        })
        .collect();
    let widest = |lines: Vec<Line>, width: fn(&Line) -> Au| {
        lines
            .iter()
            .fold(Au::ZERO, |widest, line| widest.larger(width(line)))
    };
    Span {
        min: widest(fill_lines(&narrowed, Au::ZERO), |line| line.width),
        max: widest(fill_lines(pieces, Au::from_raw(i32::MAX)), |line| {
            line.full_width
        }),
    }
}

/// The intrinsic widths of the text a childless node carries itself.
pub fn own_text_widths<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    font_size: Au,
) -> Result<Span, CssError> {
    let styled = context.node(node_id)?;
    let setting = Setting::of(context, styled.style(), font_size, None);
    let pieces = own_pieces(context, styled, setting)?;
    Ok(run_widths(&pieces, &BTreeMap::new()))
}

// ---- fragment emission ----------------------------------------------------

mod breaking;
mod case;
mod ellipsis;
mod emit;
mod entry;
mod extent;
mod fill;
mod justify;
mod piece;
mod place;
mod reach;
mod segment;
mod spacing;
mod split;
mod text_item;

use breaking::{Join, Rules};
pub use case::transform_text;
use ellipsis::Ellipsis;
use emit::Emitter;
use entry::{Entry, TextEntry};
use extent::Extent;
use fill::{Line, fill_lines};
use piece::{Metrics, Piece, PieceKind};
use place::{Placed, Placements, place};
use segment::{Setting, is_collapsible, pieces_of};
pub use split::{InlineItem, block_descendants};
use split::{Walk, push_reversed};
pub use text_item::TextSequence;
