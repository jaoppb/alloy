//! The inline formatting context (v0.5 B4, step 2).
//!
//! A run of inline-level boxes becomes a stack of **line boxes**: the text is
//! white-space-processed (CSS Text L3 §4.1.1), segmented into words and break
//! opportunities, measured **through the [`crate::TextMeasurer`] port** — no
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
use std::rc::Rc;

use graphics::{Au, Point, Rect};

use crate::application::ports::TextMeasurer;
use crate::domain::computed::inline_style::{TextAlign, WhiteSpace};
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::styled_tree::StyledNode;
use crate::domain::text::TextMetrics;
use crate::infrastructure::layout::box_model;
use crate::infrastructure::layout::context::{BlockInput, BlockResult, ContentFlow, LayoutContext};
use crate::infrastructure::layout::driver::{Request, Step};
use crate::infrastructure::layout::fragment::rect_at;
use crate::infrastructure::layout::intrinsic::Span;

/// The one space a collapsed run of white space becomes.
const COLLAPSED_SPACE: &str = " ";

/// What a piece of segmented text is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PieceKind {
    /// Ink: a word, or a whole preserved line under `white-space: pre`.
    Word,
    /// A single space between two words — a soft wrap opportunity.
    Space,
    /// A `\n` under `white-space: pre` or a `<br>` — a mandatory break.
    Break,
    /// An atomic inline (`inline-block`): placed like a word, never split.
    Atomic,
    /// Where an inline box with no content sits.
    Mark,
}

/// One measured piece of an inline run, with the text it draws — `None` for
/// an atomic inline and a forced break, which draw none.
#[derive(Clone)]
struct Piece {
    node: SnapshotId,
    kind: PieceKind,
    metrics: TextMetrics,
    white_space: WhiteSpace,
    text: Option<Rc<str>>,
}

/// How a line box ended: where the filler wrapped, or at a mandatory break.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineEnd {
    /// The next piece did not fit, or the run ran out.
    Wrapped,
    /// A `\n` under `white-space: pre` or a `<br>` closed it.
    Forced,
}

/// One line box: the pieces on it, the extents that position them, and how it
/// ended.
struct Line {
    pieces: Vec<Piece>,
    width: Au,
    ascent: Au,
    descent: Au,
    end: LineEnd,
}

impl Line {
    const fn new() -> Self {
        Self {
            pieces: Vec::new(),
            width: Au::ZERO,
            ascent: Au::ZERO,
            descent: Au::ZERO,
            end: LineEnd::Wrapped,
        }
    }

    const fn end_at_forced_break(&mut self) {
        self.end = LineEnd::Forced;
    }

    /// Whether a mandatory break closed this line — such a line is never
    /// justified (CSS Text L3 §7.3).
    fn ends_at_forced_break(&self) -> bool {
        self.end == LineEnd::Forced
    }

    fn push(&mut self, piece: Piece) {
        let metrics = piece.metrics;
        self.width = self.width.saturating_add(metrics.width());
        self.ascent = self.ascent.larger(metrics.baseline());
        self.descent = self.descent.larger(metrics.descent());
        self.pieces.push(piece);
    }

    const fn height(&self) -> Au {
        self.ascent.saturating_add(self.descent)
    }

    const fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// How many soft wrap opportunities sit between this line's words — the
    /// gaps `text-align: justify` widens.
    fn gap_count(&self) -> usize {
        self.pieces
            .iter()
            .filter(|piece| piece.kind == PieceKind::Space)
            .count()
    }
}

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
    pending: Vec<(SnapshotId, BlockInput)>,
    input: BlockInput,
    align: TextAlign,
    run: Run,
    /// The atomic inline asked for and not yet answered.
    asked: Option<SnapshotId>,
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
        }
    }

    /// Walks the run until it meets an atomic inline to be laid out, or ends.
    pub fn resume<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
        answer: Option<BlockResult>,
    ) -> Result<Step<ContentFlow>, CssError> {
        if let (Some(node_id), Some(result)) = (self.asked.take(), answer) {
            push_atom(context.node(node_id)?, result, &mut self.run);
        }
        loop {
            let Some((node_id, input)) = self.pending.pop() else {
                if self.start_next_item() {
                    continue;
                }
                return self.finish(context).map(Step::Done);
            };
            if let Some(input) = collect(context, node_id, input, self)? {
                self.asked = Some(node_id);
                return Ok(Step::Need(Request::InlineBlock(node_id, input)));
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
            let Some((node_id, input)) = self.pending.pop() else {
                if self.start_next_item() {
                    continue;
                }
                return Ok(Step::Done(run_widths(&self.run.pieces, &self.run.narrow)));
            };
            if let Some(input) = collect(context, node_id, input, self)? {
                let Some(widths) = context.widths(node_id) else {
                    self.pending.push((node_id, input));
                    let font_size = input.parent_font_size();
                    return Ok(Step::Need(Request::Widths(node_id, font_size)));
                };
                push_measured_atom(context.node(node_id)?, widths.outer(), &mut self.run);
            }
        }
    }

    fn start_next_item(&mut self) -> bool {
        let Some(item) = self.items.get(self.started).copied() else {
            return false;
        };
        self.started = self.started.saturating_add(1);
        self.run.walk = item.walk();
        self.pending.push((item.node(), self.input));
        true
    }

    fn finish<M: TextMeasurer>(
        &mut self,
        context: &LayoutContext<'_, M>,
    ) -> Result<ContentFlow, CssError> {
        let run = core::mem::replace(&mut self.run, Run::new());
        let placements = place_run(&run.pieces, self.input.containing_width(), self.align);
        let marks_only = placements.holds_marks_only();
        let mut emitter = Emitter::new(context, &placements, run.atoms);
        for item in &self.items {
            emitter.emit_node(item.node())?;
        }
        if marks_only {
            return Ok(ContentFlow::marks(emitter.finish()));
        }
        Ok(ContentFlow::new(placements.height, emitter.finish()))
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
    let mut pieces = Vec::new();
    collect_text(context, styled, input.parent_font_size(), &mut pieces)?;
    let placements = place_run(&pieces, input.containing_width(), align);
    let mut emitter = Emitter::new(context, &placements, Atoms::new());
    emitter.emit_box(styled)?;
    Ok(ContentFlow::new(placements.height, emitter.finish()))
}

fn place_run(pieces: &[Piece], content_width: Au, align: TextAlign) -> Placements {
    let lines = fill_lines(pieces, content_width);
    place(&lines, content_width, align)
}

// ---- collection and white-space processing --------------------------------

/// What collecting a run produced: its measured pieces in document order, and
/// the laid-out atomic inlines some of those pieces stand for; with where the
/// walk of the item being collected stands against that item's stretch.
struct Run {
    pieces: Vec<Piece>,
    atoms: Atoms,
    walk: Walk,
    /// The min-content width of each atomic inline, when measuring.
    narrow: BTreeMap<SnapshotId, Au>,
}

impl Run {
    const fn new() -> Self {
        Self {
            pieces: Vec::new(),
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

/// Visits one inline-level node, appending its measured pieces; its children
/// are queued, so the run is walked in document order. An inline box
/// contributes nothing itself; its descendants do. An atomic inline
/// contributes one piece for its whole box — its input is returned, for the
/// caller to have it laid out — and a `display: none` node contributes nothing
/// at all. A block-level descendant is never walked into: it only moves the
/// walk across the item's stretch, and only content inside that stretch is
/// kept.
fn collect<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    input: BlockInput,
    flow: &mut InlineFlow,
) -> Result<Option<BlockInput>, CssError> {
    let run = &mut flow.run;
    let styled = context.node(node_id)?;
    if styled.is_foreign_descendant() || run.walk.is_done() {
        return Ok(None);
    }
    let style = styled.style();
    let display = style.display();
    if display.is_none() {
        return Ok(None);
    }
    if !display.is_inline_level() {
        run.walk.cross(node_id);
        return Ok(None);
    }
    if styled.is_atomic_inline() {
        return Ok(run.walk.takes_content().then_some(input));
    }
    let font_size = box_model::font_size_of(style, context.fonts(input.parent_font_size()));
    if styled.role().is_line_break() {
        return collect_line_break(context, styled, font_size, run).map(|()| None);
    }
    if styled.text().is_none() {
        if run.walk.takes_content() && !has_content(context, styled)? {
            run.pieces.push(mark(styled));
        }
        queue_children(styled, input.with_parent_font_size(font_size), flow);
        return Ok(None);
    }
    if !run.walk.takes_content() {
        return Ok(None);
    }
    collect_text(context, styled, font_size, &mut run.pieces).map(|()| None)
}

/// Whether an inline box holds an element or some text that is not white space.
fn has_content<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
) -> Result<bool, CssError> {
    for child in styled.children().iter() {
        let text = context.node(child)?.text();
        if text.is_none_or(|run| !run.as_str().trim().is_empty()) {
            return Ok(true);
        }
    }
    Ok(false)
}

const fn mark(styled: &StyledNode) -> Piece {
    Piece {
        node: styled.node(),
        kind: PieceKind::Mark,
        metrics: TextMetrics::new(Au::ZERO, Au::ZERO),
        white_space: styled.style().white_space(),
        text: None,
    }
}

fn queue_children(styled: &StyledNode, input: BlockInput, flow: &mut InlineFlow) {
    let children = styled.children().iter().map(|child| (child, input));
    push_reversed(&mut flow.pending, children);
}

/// Keeps a laid-out atomic inline as one piece its margin box wide and tall,
/// with its baseline on its bottom margin edge.
fn push_atom(styled: &StyledNode, result: BlockResult, run: &mut Run) {
    let node_id = styled.node();
    let metrics = TextMetrics::new(result.outer_width(), result.outer_height());
    let style = styled.style();
    run.pieces.push(Piece {
        node: node_id,
        kind: PieceKind::Atomic,
        metrics,
        white_space: style.white_space(),
        text: None,
    });
    run.atoms.insert(node_id, result);
}

/// An atomic inline measured but not laid out: its piece is as wide as its
/// max-content margin box.
fn push_measured_atom(styled: &StyledNode, widths: Span, run: &mut Run) {
    let node = styled.node();
    run.narrow.insert(node, widths.min);
    run.pieces.push(Piece {
        node,
        kind: PieceKind::Atomic,
        metrics: TextMetrics::new(widths.max, Au::ZERO),
        white_space: styled.style().white_space(),
        text: None,
    });
}

/// The widest line of `pieces` when none has to wrap, and when every one wraps
/// wherever it may, with each atomic inline at its `narrow` width.
fn run_widths(pieces: &[Piece], narrow: &BTreeMap<SnapshotId, Au>) -> Span {
    let narrowed: Vec<Piece> = pieces
        .iter()
        .map(|piece| {
            let mut piece = piece.clone();
            if let Some(width) = narrow.get(&piece.node) {
                piece.metrics = TextMetrics::new(*width, Au::ZERO);
            }
            piece
        })
        .collect();
    Span {
        min: widest_line(&narrowed, Au::ZERO),
        max: widest_line(pieces, Au::from_raw(i32::MAX)),
    }
}

fn widest_line(pieces: &[Piece], limit: Au) -> Au {
    fill_lines(pieces, limit)
        .iter()
        .fold(Au::ZERO, |widest, line| widest.larger(line.width))
}

/// The intrinsic widths of the text a childless node carries itself.
pub fn own_text_widths<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    font_size: Au,
) -> Result<Span, CssError> {
    let mut pieces = Vec::new();
    collect_text(context, context.node(node_id)?, font_size, &mut pieces)?;
    Ok(run_widths(&pieces, &BTreeMap::new()))
}

/// A `<br>` ends its line like a `\n` under `white-space: pre`, its strut set
/// at its own font size (WHATWG HTML §15.3.4, issue #82).
fn collect_line_break<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
    font_size: Au,
    run: &mut Run,
) -> Result<(), CssError> {
    if !run.walk.takes_content() {
        return Ok(());
    }
    let style = styled.style();
    let setting = Setting::new(font_size, style.white_space());
    push_break(context, styled.node(), setting, &mut run.pieces)
}

/// The character data of `styled`, set at `font_size`.
fn collect_text<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
    font_size: Au,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    let Some(run) = styled.text() else {
        return Ok(());
    };
    let style = styled.style();
    append_text(
        context,
        styled.node(),
        Setting::new(font_size, style.white_space()),
        run.as_str(),
        pieces,
    )
}

/// The two things segmentation needs to know about the node the text came from.
#[derive(Clone, Copy)]
struct Setting {
    font_size: Au,
    white_space: WhiteSpace,
}

impl Setting {
    const fn new(font_size: Au, white_space: WhiteSpace) -> Self {
        Self {
            font_size,
            white_space,
        }
    }
}

fn append_text<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    text: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if setting.white_space.collapses_spaces() {
        return append_collapsed(context, node_id, setting, text, pieces);
    }
    append_preserved(context, node_id, setting, text, pieces)
}

/// `white-space: normal` / `nowrap`: every run of white space becomes one
/// space, and a hyphen inside a word is a further break opportunity
/// (a simplified UAX #14).
fn append_collapsed<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    text: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    let leading = text.starts_with(char::is_whitespace);
    let trailing = text.ends_with(char::is_whitespace);
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return append_border_space(context, node_id, setting, leading, pieces);
    }
    append_space_when(context, node_id, setting, leading, pieces)?;
    append_words(context, node_id, setting, &words, pieces)?;
    append_space_when(context, node_id, setting, trailing, pieces)
}

/// A run made only of white space still separates its neighbours.
fn append_border_space<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    any: bool,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    append_space_when(context, node_id, setting, any, pieces)
}

fn append_words<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    words: &[&str],
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    for (index, word) in words.iter().enumerate() {
        append_separator(context, node_id, setting, index, pieces)?;
        append_word_parts(context, node_id, setting, word, pieces)?;
    }
    Ok(())
}

fn append_separator<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    index: usize,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    append_space_when(context, node_id, setting, index > 0, pieces)
}

/// A hyphenated word breaks after each hyphen, with the hyphen staying on the
/// left-hand part — the one UAX #14 rule this cut implements beyond the space.
fn append_word_parts<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    word: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    for part in hyphen_parts(word) {
        let metrics = context.measure(&part, setting.font_size)?;
        pieces.push(piece(node_id, PieceKind::Word, metrics, setting).drawing(&part));
    }
    Ok(())
}

/// `well-known` → `["well-", "known"]`; a word with no hyphen is one part.
fn hyphen_parts(word: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    for character in word.chars() {
        current.push(character);
        flush_after_hyphen(&mut parts, &mut current, character);
    }
    push_remainder(&mut parts, current);
    parts
}

fn flush_after_hyphen(parts: &mut Vec<String>, current: &mut String, character: char) {
    if character != '-' {
        return;
    }
    parts.push(core::mem::take(current));
}

fn push_remainder(parts: &mut Vec<String>, current: String) {
    if current.is_empty() {
        return;
    }
    parts.push(current);
}

fn append_space_when<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    wanted: bool,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if !wanted {
        return Ok(());
    }
    let metrics = context.measure(COLLAPSED_SPACE, setting.font_size)?;
    pieces.push(piece(node_id, PieceKind::Space, metrics, setting).drawing(COLLAPSED_SPACE));
    Ok(())
}

/// `white-space: pre`: nothing collapses, and only a `\n` breaks a line.
fn append_preserved<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    text: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    for (index, line) in text.split('\n').enumerate() {
        append_forced_break(context, node_id, setting, index, pieces)?;
        append_preserved_line(context, node_id, setting, line, pieces)?;
    }
    Ok(())
}

fn append_forced_break<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    index: usize,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if index == 0 {
        return Ok(());
    }
    push_break(context, node_id, setting, pieces)
}

/// A mandatory break, measured as empty text so a line it holds alone is one
/// strut high.
fn push_break<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    let metrics = context.measure("", setting.font_size)?;
    pieces.push(piece(node_id, PieceKind::Break, metrics, setting));
    Ok(())
}

fn append_preserved_line<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: Setting,
    line: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if line.is_empty() {
        return Ok(());
    }
    let metrics = context.measure(line, setting.font_size)?;
    pieces.push(piece(node_id, PieceKind::Word, metrics, setting).drawing(line));
    Ok(())
}

const fn piece(node: SnapshotId, kind: PieceKind, metrics: TextMetrics, setting: Setting) -> Piece {
    Piece {
        node,
        kind,
        metrics,
        white_space: setting.white_space,
        text: None,
    }
}

impl Piece {
    /// This piece drawing `text`.
    fn drawing(self, text: &str) -> Self {
        Self {
            text: Some(Rc::from(text)),
            ..self
        }
    }
}

// ---- line filling ---------------------------------------------------------

/// Greedy line breaking: a word that does not fit opens a new line, and the
/// space that would have preceded it is dropped. A word wider than the whole
/// line overflows rather than being split — there is no hyphenation here.
fn fill_lines(pieces: &[Piece], limit: Au) -> Vec<Line> {
    let mut filler = LineFiller::new(limit);
    for piece in pieces {
        filler.absorb(piece.clone());
    }
    filler.finish()
}

struct LineFiller {
    lines: Vec<Line>,
    current: Line,
    pending_space: Option<Piece>,
    /// Marks waiting for the piece that follows them, so each sits on its line.
    marks: Vec<Piece>,
    limit: Au,
}

impl LineFiller {
    const fn new(limit: Au) -> Self {
        Self {
            lines: Vec::new(),
            current: Line::new(),
            pending_space: None,
            marks: Vec::new(),
            limit,
        }
    }

    fn absorb(&mut self, piece: Piece) {
        match piece.kind {
            PieceKind::Break => self.force_break(piece),
            PieceKind::Space => self.hold_space(piece),
            PieceKind::Word | PieceKind::Atomic => self.place_word(piece),
            PieceKind::Mark => self.marks.push(piece),
        }
    }

    fn force_break(&mut self, piece: Piece) {
        self.pending_space = None;
        self.absorb_empty_line(piece);
        self.flush_marks();
        self.current.end_at_forced_break();
        self.close();
    }

    /// A `\n` or a `<br>` on an otherwise empty line still occupies one
    /// line's height.
    fn absorb_empty_line(&mut self, piece: Piece) {
        if !self.current.is_empty() {
            return;
        }
        self.current.push(piece);
    }

    fn hold_space(&mut self, piece: Piece) {
        if self.current.is_empty() {
            return;
        }
        self.pending_space = Some(piece);
    }

    fn place_word(&mut self, piece: Piece) {
        if self.overflows(&piece) {
            self.pending_space = None;
            self.close();
        }
        self.flush_pending_space();
        self.flush_marks();
        self.current.push(piece);
    }

    fn flush_marks(&mut self) {
        for mark in core::mem::take(&mut self.marks) {
            self.current.push(mark);
        }
    }

    /// Marks after the last content stay on its line; a run of marks alone
    /// makes one line with no height.
    fn flush_trailing_marks(&mut self) {
        if !self.current.is_empty() {
            return self.flush_marks();
        }
        let Some(last) = self.lines.last_mut() else {
            return self.flush_marks();
        };
        for mark in core::mem::take(&mut self.marks) {
            last.push(mark);
        }
    }

    fn overflows(&self, piece: &Piece) -> bool {
        if self.current.is_empty() || !piece.white_space.allows_soft_wrap() {
            return false;
        }
        let metrics = piece.metrics;
        let space = self.pending_width();
        let candidate = self
            .current
            .width
            .saturating_add(space)
            .saturating_add(metrics.width());
        candidate > self.limit
    }

    fn pending_width(&self) -> Au {
        self.pending_space
            .as_ref()
            .map_or(Au::ZERO, |space| space.metrics.width())
    }

    fn flush_pending_space(&mut self) {
        let Some(space) = self.pending_space.take() else {
            return;
        };
        self.current.push(space);
    }

    fn close(&mut self) {
        let finished = core::mem::replace(&mut self.current, Line::new());
        self.lines.push(finished);
    }

    fn finish(mut self) -> Vec<Line> {
        self.flush_trailing_marks();
        if !self.current.is_empty() {
            self.close();
        }
        self.lines
    }
}

// ---- alignment and placement ---------------------------------------------

/// Where every piece ended up, and how tall the whole run is.
struct Placements {
    height: Au,
    pieces: Vec<Placed>,
}

/// One piece on its line: whose it is, where it sits, which line box holds it
/// (0-based), and the text it draws.
struct Placed {
    node: SnapshotId,
    rect: Rect,
    line: usize,
    text: Option<Rc<str>>,
    is_mark: bool,
}

impl Placements {
    fn holds_marks_only(&self) -> bool {
        !self.pieces.is_empty() && self.pieces.iter().all(|placed| placed.is_mark)
    }
}

fn place(lines: &[Line], content_width: Au, align: TextAlign) -> Placements {
    let mut cursor = Au::ZERO;
    let mut pieces = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let last = index.saturating_add(1) == lines.len();
        place_line(
            line,
            LinePlacement::new(content_width, align, cursor, last),
            index,
            &mut pieces,
        );
        cursor = cursor.saturating_add(line.height());
    }
    Placements {
        height: cursor,
        pieces,
    }
}

/// Everything one line needs to know about where it sits and how it aligns.
#[derive(Clone, Copy)]
struct LinePlacement {
    content_width: Au,
    align: TextAlign,
    top: Au,
    is_last: bool,
}

impl LinePlacement {
    const fn new(content_width: Au, align: TextAlign, top: Au, is_last: bool) -> Self {
        Self {
            content_width,
            align,
            top,
            is_last,
        }
    }
}

fn place_line(line: &Line, placement: LinePlacement, line_index: usize, placed: &mut Vec<Placed>) {
    let mut cursor = start_offset(line, placement);
    let extra = justification(line, placement);
    let mut index = 0_usize;
    for piece in &line.pieces {
        let is_mark = piece.kind == PieceKind::Mark;
        let widened = widened_width(piece, extra, index);
        index = index.saturating_add(usize::from(!is_mark));
        let rect = piece_rect(line, piece, Point::new(cursor, placement.top));
        placed.push(Placed {
            node: piece.node,
            rect,
            line: line_index,
            text: piece.text.clone(),
            is_mark,
        });
        cursor = cursor.saturating_add(widened);
    }
}

fn piece_rect(line: &Line, piece: &Piece, origin: Point) -> Rect {
    let metrics = piece.metrics;
    // A mark sits at its line's top, where a link to it should scroll.
    if piece.kind == PieceKind::Mark {
        return rect_at(origin, Au::ZERO, Au::ZERO);
    }
    let top = origin
        .vertical()
        .saturating_add(line.ascent)
        .saturating_sub(metrics.baseline());
    rect_at(
        Point::new(origin.horizontal(), top),
        metrics.width(),
        metrics.height(),
    )
}

/// The `text-align` offset of a line's first piece. `justify` starts flush
/// left and widens the gaps instead.
const fn start_offset(line: &Line, placement: LinePlacement) -> Au {
    let free = placement.content_width.saturating_sub(line.width);
    if free.is_negative() {
        return Au::ZERO;
    }
    match placement.align {
        TextAlign::Left | TextAlign::Justify => Au::ZERO,
        TextAlign::Right => free,
        TextAlign::Center => half(free),
    }
}

const fn half(value: Au) -> Au {
    Au::from_raw(value.raw() / 2)
}

/// How much every inter-word gap grows under `text-align: justify`. The last
/// line of a block and a line a forced break ends are never justified: the
/// initial `text-align-last: auto` starts them (CSS Text L3 §7.3).
fn justification(line: &Line, placement: LinePlacement) -> Extra {
    if placement.align != TextAlign::Justify || placement.is_last || line.ends_at_forced_break() {
        return Extra::NONE;
    }
    let free = placement.content_width.saturating_sub(line.width);
    if free.is_negative() || free.is_zero() {
        return Extra::NONE;
    }
    Extra::spread(free, line.gap_count())
}

/// A quantity split evenly over the gaps of one line, remainder first, so the
/// result is exact and deterministic.
#[derive(Clone, Copy)]
struct Extra {
    per_gap: i32,
    remainder: i32,
}

impl Extra {
    const NONE: Self = Self {
        per_gap: 0,
        remainder: 0,
    };

    fn spread(free: Au, gaps: usize) -> Self {
        let Ok(count) = i32::try_from(gaps) else {
            return Self::NONE;
        };
        if count == 0 {
            return Self::NONE;
        }
        let raw = free.raw();
        let per_gap = raw.checked_div(count).unwrap_or(0);
        let remainder = raw.checked_rem(count).unwrap_or(0);
        Self { per_gap, remainder }
    }

    /// The extra given to the gap at `index` among the ones already widened.
    fn share(self, widened: i32) -> Au {
        let bonus = i32::from(widened < self.remainder);
        Au::from_raw(self.per_gap.saturating_add(bonus))
    }
}

/// A gap's advance under justification is its own width plus its share; every
/// other piece advances by its own width.
fn widened_width(piece: &Piece, extra: Extra, index: usize) -> Au {
    let metrics = piece.metrics;
    if piece.kind != PieceKind::Space {
        return metrics.width();
    }
    let Ok(position) = i32::try_from(index) else {
        return metrics.width();
    };
    metrics.width().saturating_add(extra.share(position))
}

// ---- fragment emission ----------------------------------------------------

mod emit;
mod split;
mod text_item;

use emit::Emitter;
pub use split::{InlineItem, block_descendants};
use split::{Walk, push_reversed};
pub use text_item::TextSequence;
