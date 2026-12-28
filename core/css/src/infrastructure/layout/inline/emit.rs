//! Fragment emission for one inline run: placed pieces become fragments.
//!
//! An inline box or a text node gets **one fragment per line box it touches**
//! (#134): the bounding rectangle of what its subtree put on that line, never
//! one rectangle spanning several lines. A text node's fragment also carries
//! the text it holds on that line, so a painter draws exactly what layout
//! placed. An atomic inline keeps its own laid-out fragments, moved onto its
//! slot on the line.

use std::collections::BTreeMap;

use graphics::{Au, FontId, FontSize, GlyphInstance, GlyphRun, Point, Rect};

use super::split::push_reversed;
use super::{Atoms, Placed, Placements};
use crate::application::ports::TextMeasurer;
use crate::domain::computed::intrinsic::IntrinsicSize;
use crate::domain::dom_snapshot::{ChildIds, SnapshotId};
use crate::domain::error::CssError;
use crate::domain::layout_box_tree::{BoxEdges, FragmentText, PlacedRun};
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::context::LayoutContext;
use crate::infrastructure::layout::fragment::{Fragment, Fragments, rect_at};

/// Turns placed pieces into fragments, in document order: an inline box's
/// fragments (one per line, top to bottom) first, then the boxes it contains.
pub(super) struct Emitter<'run, 'tree, M> {
    context: &'run LayoutContext<'tree, M>,
    pieces: PiecesByNode<'run>,
    atoms: Atoms,
    fragments: Fragments,
}

impl<'run, 'tree, M: TextMeasurer> Emitter<'run, 'tree, M> {
    pub(super) fn new(
        context: &'run LayoutContext<'tree, M>,
        placements: &'run Placements,
        atoms: Atoms,
    ) -> Self {
        Self {
            context,
            pieces: PiecesByNode::of(placements),
            atoms,
            fragments: Fragments::new(),
        }
    }

    pub(super) fn emit_node(&mut self, node_id: SnapshotId) -> Result<(), CssError> {
        let styled = self.context.node(node_id)?;
        let display = styled.style().display();
        // A block-level descendant left this run when the run split around it
        // (CSS 2.1 §9.2.1.1): it holds no piece here, so its subtree is not
        // walked, once per run, for nothing.
        if !display.is_inline_level() {
            return Ok(());
        }
        if styled.is_atomic_inline() {
            self.emit_atom(node_id);
            return Ok(());
        }
        self.emit_box(styled)
    }

    /// An inline box's or a text node's fragment on every line it touches,
    /// then its descendants', in document order.
    pub(super) fn emit_box(&mut self, styled: &'tree StyledNode) -> Result<(), CssError> {
        let subtree = self.subtree_of(styled)?;
        let bounds = self.line_bounds(&subtree);
        for member in subtree {
            self.emit_member(member, &bounds);
        }
        Ok(())
    }

    /// `root` and the inline-level nodes under it, parents first. An atomic
    /// inline lays its own content out, so it is not walked into; a
    /// block-level node is not part of the run at all.
    fn subtree_of(&self, root: &'tree StyledNode) -> Result<Vec<Member<'tree>>, CssError> {
        let mut members = Vec::new();
        let mut pending = vec![Member::Box(root)];
        while let Some(member) = pending.pop() {
            if let Member::Box(styled) = member {
                self.queue_children(styled, &mut pending)?;
            }
            members.push(member);
        }
        Ok(members)
    }

    fn queue_children(
        &self,
        styled: &StyledNode,
        pending: &mut Vec<Member<'tree>>,
    ) -> Result<(), CssError> {
        let mut children = Vec::new();
        for child in styled.children().iter() {
            let node = self.context.node(child)?;
            children.extend(Member::of(node));
        }
        push_reversed(pending, children.into_iter());
        Ok(())
    }

    /// What each member's whole subtree put on each line, as one bounding
    /// rectangle per line — in one pass, children before their parents.
    fn line_bounds(&self, subtree: &[Member<'tree>]) -> BTreeMap<SnapshotId, LineBounds> {
        let mut bounds: BTreeMap<SnapshotId, LineBounds> = BTreeMap::new();
        for member in subtree.iter().rev() {
            let mut own = self.pieces.bounds_of(member.node());
            for child in member.children() {
                own.absorb(bounds.get(&child));
            }
            // A missing entry already reads as "no lines", and a split inline box
            // walks its members once per run (#182).
            if !own.is_empty() {
                bounds.insert(member.node(), own);
            }
        }
        bounds
    }

    fn emit_member(&mut self, member: Member<'tree>, bounds: &BTreeMap<SnapshotId, LineBounds>) {
        let styled = match member {
            Member::Atom(node_id) => return self.emit_atom(node_id),
            Member::Box(styled) => styled,
        };
        let Some(lines) = bounds.get(&styled.node()) else {
            return;
        };
        for (line, rect) in lines.lines() {
            let fragment = self.line_fragment(styled, line, rect);
            self.fragments.push(fragment);
        }
    }

    fn line_fragment(&self, styled: &StyledNode, line: usize, rect: Rect) -> Fragment {
        let fragment = Fragment::new(
            styled.node(),
            rect,
            BoxEdges::ZERO,
            IntrinsicSize::Resolved,
            ChildIds::from_ids(styled.children().iter()),
        );
        let Some(text) = self.text_on(styled, line, rect.origin()) else {
            return fragment;
        };
        fragment.with_text(text)
    }

    /// The text a text node put on `line` and its glyphs, placed from the
    /// fragment's `origin`; `None` for an element.
    fn text_on(&self, styled: &StyledNode, line: usize, origin: Point) -> Option<FragmentText> {
        styled.text()?;
        let on_line = self.pieces.on(styled.node());
        let on_line = on_line.filter(|placed| placed.line == line);
        Some(fragment_text(on_line, origin))
    }

    /// The ellipsis of each line cut short, as a text fragment of `container`.
    pub(super) fn emit_ellipses(&mut self, container: &StyledNode, ellipses: &[Placed]) {
        for placed in ellipses {
            let fragment = Fragment::new(
                container.node(),
                placed.rect,
                BoxEdges::ZERO,
                IntrinsicSize::Resolved,
                ChildIds::from_ids(container.children().iter()),
            );
            let text = fragment_text([placed], placed.rect.origin());
            self.fragments.push(fragment.with_text(text));
        }
    }

    /// The atom's piece occupies its margin box; its fragments are relative to
    /// its border-box origin, one margin in from that.
    fn emit_atom(&mut self, node_id: SnapshotId) {
        let Some(result) = self.atoms.take(node_id) else {
            return;
        };
        let Some(placed) = self.pieces.atom(node_id) else {
            return;
        };
        let slot = placed.rect;
        if placed.is_removed {
            let fragments = result.into_fragments().collapsed(slot.origin());
            self.fragments.absorb(fragments);
            return;
        }
        let margin = result.edges().margin();
        let horizontal = slot.min_x().saturating_add(margin.left());
        let vertical = slot.min_y().saturating_add(margin.top());
        self.fragments
            .absorb(result.into_fragments().translated(horizontal, vertical));
    }

    pub(super) fn finish(self) -> Fragments {
        self.fragments
    }
}

/// The text `placed` put on one line, its glyphs placed from `origin`.
fn fragment_text<'run>(
    placed: impl IntoIterator<Item = &'run Placed>,
    origin: Point,
) -> FragmentText {
    let mut text = String::new();
    let mut runs = PlacedRuns::from_origin(origin);
    let mut baseline = Au::ZERO;
    for placed in placed {
        text.extend(placed.text.as_deref());
        baseline = placed.baseline.saturating_sub(origin.vertical());
        runs.add(placed);
    }
    FragmentText::new(text)
        .with_baseline(baseline)
        .with_runs(runs.finish())
}

/// The glyphs of one fragment, gathered into one run per stretch of a face.
struct PlacedRuns {
    origin: Point,
    runs: Vec<((FontId, FontSize), GlyphRun)>,
}

impl PlacedRuns {
    const fn from_origin(origin: Point) -> Self {
        Self {
            origin,
            runs: Vec::new(),
        }
    }

    fn add(&mut self, placed: &Placed) {
        let left = placed.rect.min_x().saturating_sub(self.origin.horizontal());
        let baseline = placed.baseline.saturating_sub(self.origin.vertical());
        for glyph in placed.glyphs.iter() {
            let position = Point::new(left.saturating_add(glyph.offset()), baseline);
            self.push(glyph.face(), GlyphInstance::new(glyph.glyph(), position));
        }
    }

    fn push(&mut self, face: (FontId, FontSize), glyph: GlyphInstance) {
        if let Some((_, run)) = self.runs.last_mut().filter(|(last, _)| *last == face) {
            run.push(glyph);
            return;
        }
        self.runs.push((face, GlyphRun::from_glyphs([glyph])));
    }

    fn finish(self) -> impl Iterator<Item = PlacedRun> {
        self.runs
            .into_iter()
            .map(|((font, size), glyphs)| PlacedRun::new(font, size, glyphs))
    }
}

/// One node of the subtree being emitted.
#[derive(Clone, Copy)]
enum Member<'tree> {
    /// An inline box or a text node.
    Box(&'tree StyledNode),
    Atom(SnapshotId),
}

impl<'tree> Member<'tree> {
    /// `node` as part of an inline run, or `None` for one that left it.
    const fn of(node: &'tree StyledNode) -> Option<Self> {
        if !node.style().display().is_inline_level() {
            return None;
        }
        if node.is_atomic_inline() {
            return Some(Self::Atom(node.node()));
        }
        Some(Self::Box(node))
    }

    const fn node(self) -> SnapshotId {
        match self {
            Self::Box(styled) => styled.node(),
            Self::Atom(node_id) => node_id,
        }
    }

    /// The nodes whose lines count towards this one's.
    fn children(self) -> impl Iterator<Item = SnapshotId> + 'tree {
        let styled = match self {
            Self::Box(styled) => Some(styled),
            Self::Atom(_) => None,
        };
        styled.into_iter().flat_map(|node| node.children().iter())
    }
}

/// The run's placed pieces, grouped by whose they are.
struct PiecesByNode<'run> {
    by_node: BTreeMap<SnapshotId, Vec<&'run Placed>>,
}

impl<'run> PiecesByNode<'run> {
    fn of(placements: &'run Placements) -> Self {
        let mut by_node: BTreeMap<SnapshotId, Vec<&'run Placed>> = BTreeMap::new();
        for placed in &placements.pieces {
            by_node.entry(placed.node).or_default().push(placed);
        }
        Self { by_node }
    }

    fn on(&self, node_id: SnapshotId) -> impl Iterator<Item = &'run Placed> + '_ {
        self.by_node.get(&node_id).into_iter().flatten().copied()
    }

    /// The one piece an atomic inline is on its line.
    fn atom(&self, node_id: SnapshotId) -> Option<&'run Placed> {
        self.on(node_id).next()
    }

    /// What `node_id`'s own pieces cover on each line.
    fn bounds_of(&self, node_id: SnapshotId) -> LineBounds {
        let mut bounds = LineBounds::new();
        for placed in self.on(node_id) {
            if placed.is_mark {
                bounds.add_mark(placed.line, placed.rect);
                continue;
            }
            bounds.add(placed.line, placed.rect);
        }
        bounds
    }
}

/// One bounding rectangle per line index, ordered top to bottom. Marks are
/// kept apart: they count only for a box that put nothing else on any line.
struct LineBounds {
    by_line: BTreeMap<usize, Rect>,
    marks: BTreeMap<usize, Rect>,
}

impl LineBounds {
    const fn new() -> Self {
        Self {
            by_line: BTreeMap::new(),
            marks: BTreeMap::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.by_line.is_empty() && self.marks.is_empty()
    }

    fn add_mark(&mut self, line: usize, rect: Rect) {
        self.marks.entry(line).or_insert(rect);
    }

    fn add(&mut self, line: usize, rect: Rect) {
        let merged = self
            .by_line
            .get(&line)
            .map_or(rect, |existing| union(*existing, rect));
        self.by_line.insert(line, merged);
    }

    fn absorb(&mut self, other: Option<&Self>) {
        let Some(other) = other else {
            return;
        };
        for (line, rect) in &other.by_line {
            self.add(*line, *rect);
        }
        for (line, rect) in &other.marks {
            self.add_mark(*line, *rect);
        }
    }

    fn lines(&self) -> impl Iterator<Item = (usize, Rect)> + '_ {
        let shown = if self.by_line.is_empty() {
            &self.marks
        } else {
            &self.by_line
        };
        shown.iter().map(|(line, rect)| (*line, *rect))
    }
}

fn union(left: Rect, right: Rect) -> Rect {
    let origin = Point::new(
        left.min_x().smaller(right.min_x()),
        left.min_y().smaller(right.min_y()),
    );
    let width = left
        .max_x()
        .larger(right.max_x())
        .saturating_sub(origin.horizontal());
    let height = left
        .max_y()
        .larger(right.max_y())
        .saturating_sub(origin.vertical());
    rect_at(origin, width, height)
}
