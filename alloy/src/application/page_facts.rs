//! What scrolling needs to know about a laid-out page (#371): how big it is,
//! what `overflow` on the viewport locks, and where its sections are.

use browser::{AxisLock, ScrollLocks, SectionTargets};
use css::domain::computed::overflow::{Overflow, OverflowStyle};
use css::{DomSnapshot, LayoutBox, LayoutBoxTree, NodeRef, SnapshotId, StyledNode, StyledTree};
use graphics::{Au, Point, Size};
use html::TagName;

use crate::application::overflow_clip::OverflowClips;

/// The extent, from the origin, of everything the page shows: every box's
/// visible border box and the root element's margin box, in whole pixels.
pub fn page_size(box_tree: &LayoutBoxTree, styled_tree: &StyledTree) -> Size {
    let clips = OverflowClips::new(box_tree, styled_tree);
    let root = root_element(styled_tree).map(StyledNode::node);
    let mut width = Au::ZERO;
    let mut height = Au::ZERO;
    for laid_out in box_tree.boxes_in_document_order() {
        let margin_box = (Some(laid_out.node()) == root).then(|| laid_out.margin_box());
        for area in clips.visible_part(laid_out).into_iter().chain(margin_box) {
            width = width.larger(area.max_x());
            height = height.larger(area.max_y());
        }
    }
    Size::new(up_to_a_pixel(width), up_to_a_pixel(height)).unwrap_or(Size::EMPTY)
}

const fn up_to_a_pixel(length: Au) -> Au {
    let pixel = graphics::AU_PER_PX;
    let pixels = length.raw().saturating_add(pixel - 1).div_euclid(pixel);
    Au::from_raw(pixels.saturating_mul(pixel))
}

fn root_element(styled_tree: &StyledTree) -> Option<&StyledNode> {
    styled_tree.nodes_in_document_order().find(|node| {
        let parent = node.parent().and_then(|parent| styled_tree.node(parent));
        parent.is_some_and(|parent| parent.parent().is_none())
    })
}

/// What `overflow` does to the viewport: the root element's value, or
/// `<body>`'s when the root's is the initial one (CSS Overflow L3 §3.3).
pub fn scroll_locks(styled_tree: &StyledTree) -> ScrollLocks {
    let root = root_element(styled_tree).map(|root| root.style().overflow());
    let body = || {
        let mut nodes = styled_tree.nodes_in_document_order();
        nodes
            .find(|node| node.is_body_of_root())
            .map(|body| body.style().overflow())
    };
    let taken = match root {
        Some(value) if value != OverflowStyle::initial() => Some(value),
        _ => body(),
    };
    taken.map_or_else(ScrollLocks::default, |value| {
        ScrollLocks::new(lock(value.x()), lock(value.y()))
    })
}

const fn lock(overflow: Overflow) -> AxisLock {
    match overflow {
        Overflow::Hidden => AxisLock::Hidden,
        Overflow::Clip => AxisLock::Clip,
        Overflow::Scroll => AxisLock::Scroll,
        _ => AxisLock::Free,
    }
}

/// Where each `id` and `<a name>` sits. An element with no box of its own sits
/// where its first descendant does; one with none at all has no place.
pub fn section_targets(box_tree: &LayoutBoxTree, snapshot: &DomSnapshot) -> SectionTargets {
    let places = Places::of(box_tree, snapshot);
    let mut targets = SectionTargets::default();
    let mut inert = vec![false; snapshot.len()];
    for id in snapshot.nodes_in_document_order() {
        let Some(node) = snapshot.node(id) else {
            continue;
        };
        if is_template_content(node, &mut inert) {
            continue;
        }
        record(node, places.of_node(id), &mut targets);
    }
    targets
}

/// Records whether `node` holds template contents, and says whether it is one.
fn is_template_content(node: NodeRef<'_>, inert: &mut [bool]) -> bool {
    let parent = node.parent();
    let inside = parent.is_some_and(|parent| inert.get(parent.index()) == Some(&true));
    let holds = inside || node.tag() == Some(&TagName::Template);
    if let Some(slot) = inert.get_mut(node.id().index()) {
        *slot = holds;
    }
    inside
}

fn record(node: NodeRef<'_>, place: Option<Point>, targets: &mut SectionTargets) {
    if let Some(id) = node.attribute("id") {
        targets.add_id(id, place);
    }
    if node.tag_str() == Some("a")
        && let Some(name) = node.attribute("name")
    {
        targets.add_anchor_name(name, place);
    }
}

/// The top left of each node's first box, or of its first descendant's.
struct Places(Vec<Option<Point>>);

impl Places {
    fn of(box_tree: &LayoutBoxTree, snapshot: &DomSnapshot) -> Self {
        let mut places = Self(vec![None; snapshot.len()]);
        for laid_out in box_tree.boxes_in_document_order() {
            places.take_first(laid_out);
        }
        // Children come after their parents: walking back, each node has its
        // own place settled before it offers it to its parent.
        let ids: Vec<SnapshotId> = snapshot.nodes_in_document_order().collect();
        for id in ids.into_iter().rev() {
            places.inherit(id, snapshot);
        }
        places
    }

    fn take_first(&mut self, laid_out: &LayoutBox) {
        if let Some(slot) = self.0.get_mut(laid_out.node().index()) {
            slot.get_or_insert_with(|| laid_out.border_box().origin());
        }
    }

    fn inherit(&mut self, id: SnapshotId, snapshot: &DomSnapshot) {
        let Some(node) = snapshot.node(id) else {
            return;
        };
        if self.of_node(id).is_some() {
            return;
        }
        let first = node.children().find_map(|child| self.of_node(child));
        if let Some(slot) = self.0.get_mut(id.index()) {
            *slot = first;
        }
    }

    fn of_node(&self, id: SnapshotId) -> Option<Point> {
        self.0.get(id.index()).copied().flatten()
    }
}
