//! Where `overflow` cuts a box's contents (CSS Overflow L3 §3) — the one rule
//! painting and link hit regions share.
//!
//! Every box is in normal flow or relatively positioned here (#58), so each
//! clipping ancestor cuts each descendant.

use css::domain::computed::overflow::OverflowStyle;
use css::{Display, LayoutBox, LayoutBoxTree, StyledNode, StyledTree};
use graphics::{Au, Point, Rect, Size};

/// The clips of one laid-out document, indexed by node. `None` is unclipped;
/// a clip that lets nothing through is an empty rectangle.
pub struct OverflowClips {
    own: Vec<Option<Rect>>,
    inherited: Vec<Option<Rect>>,
}

impl OverflowClips {
    pub fn new(box_tree: &LayoutBoxTree, styled_tree: &StyledTree) -> Self {
        let mut clips = Self {
            own: vec![None; styled_tree.len()],
            inherited: vec![None; styled_tree.len()],
        };
        let box_fragments = box_tree
            .boxes_in_document_order()
            .filter(|laid_out| laid_out.text().is_none());
        for laid_out in box_fragments {
            clips.record_own(laid_out, styled_tree);
        }
        // Parents come before children, so each parent is already resolved.
        for node in styled_tree.nodes_in_document_order() {
            clips.inherit(node);
        }
        clips
    }

    /// The rectangle `laid_out`'s node cuts its own contents to.
    pub fn own(&self, laid_out: &LayoutBox) -> Option<Rect> {
        self.own.get(laid_out.node().index()).copied().flatten()
    }

    /// What of `laid_out`'s border box no clip cuts away. A node's own clip
    /// cuts its text lines, never its box.
    pub fn visible_part(&self, laid_out: &LayoutBox) -> Option<Rect> {
        let index = laid_out.node().index();
        let inherited = self.inherited.get(index).copied().flatten();
        let own = laid_out.text().and_then(|_| self.own(laid_out));
        let border_box = laid_out.border_box();
        narrowed(inherited, own).map_or(Some(border_box), |clip| border_box.intersection(clip))
    }

    fn record_own(&mut self, laid_out: &LayoutBox, styled_tree: &StyledTree) {
        let Some(node) = styled_tree.node(laid_out.node()) else {
            return;
        };
        let Some(slot) = self.own.get_mut(laid_out.node().index()) else {
            return;
        };
        if applies_to(node, styled_tree) {
            *slot = clip_of(laid_out, node.style().overflow());
        }
    }

    fn inherit(&mut self, node: &StyledNode) {
        let Some(parent) = node.parent() else {
            return;
        };
        let inherited = self.inherited.get(parent.index()).copied().flatten();
        // An item's `overflow` does not cut its outside marker (issue #71).
        let own = self
            .own
            .get(parent.index())
            .copied()
            .flatten()
            .filter(|_| !node.is_outside_marker());
        if let Some(slot) = self.inherited.get_mut(node.node().index()) {
            *slot = narrowed(inherited, own);
        }
    }
}

/// Whether `node`'s `overflow` clips it. It does not on an inline box, on the
/// root, or on the `<body>` that hands its value to the viewport.
fn applies_to(node: &StyledNode, styled_tree: &StyledTree) -> bool {
    let Some(parent) = node.parent().and_then(|parent| styled_tree.node(parent)) else {
        return false;
    };
    // The root element's parent is the document, which has none.
    if parent.parent().is_none() {
        return false;
    }
    let inline_box = node.style().display() == Display::Inline
        && !node.is_replaced()
        && parent.style().display() != Display::Flex;
    let viewport_takes_it =
        node.is_body_of_root() && parent.style().overflow() == OverflowStyle::initial();
    !inline_box && !viewport_takes_it
}

/// The padding box, open on an axis that `overflow` leaves `visible`. A
/// scrolling value on either axis clips both; `clip` alone clips its own.
fn clip_of(laid_out: &LayoutBox, overflow: OverflowStyle) -> Option<Rect> {
    let scrolls = overflow.is_scroll_container();
    let clips_x = scrolls || overflow.x().is_clipped();
    let clips_y = scrolls || overflow.y().is_clipped();
    if !clips_x && !clips_y {
        return None;
    }
    let content = laid_out.content();
    let padding = laid_out.padding();
    let (left, width) = axis_extent(clips_x.then(|| {
        (
            content.min_x().saturating_sub(padding.left()),
            content.size().width().saturating_add(padding.horizontal()),
        )
    }));
    let (top, height) = axis_extent(clips_y.then(|| {
        (
            content.min_y().saturating_sub(padding.top()),
            content.size().height().saturating_add(padding.vertical()),
        )
    }));
    Size::new(width, height).map(|size| Rect::new(Point::new(left, top), size))
}

/// Where one axis of a clip starts and how long it is: unbounded for an axis
/// that does not clip.
fn axis_extent(clipped: Option<(Au, Au)>) -> (Au, Au) {
    clipped.unwrap_or((Au::ZERO, Au::MAX_EXTENT))
}

/// Both clips at once.
fn narrowed(first: Option<Rect>, second: Option<Rect>) -> Option<Rect> {
    let (Some(first), Some(second)) = (first, second) else {
        return first.or(second);
    };
    Some(
        first
            .intersection(second)
            .unwrap_or_else(|| Rect::new(Point::ORIGIN, Size::EMPTY)),
    )
}
