//! [`Fragment`] and [`Fragments`] — a laid-out box before it knows where it is.
//!
//! Every formatting context of v0.5 B4 returns fragments positioned
//! **relative** to the origin its caller will place it at (the border box for a
//! block result, the content box for a children flow), and the caller
//! translates. That is what lets `block.rs`, `inline.rs` and `flex.rs` share one
//! result shape without any of them owning a page-global cursor.

use core::fmt;
use std::rc::Rc;

use graphics::{Au, Point, Rect, Size};

use crate::domain::computed::intrinsic::IntrinsicSize;
use crate::domain::dom_snapshot::{ChildIds, SnapshotId};
use crate::domain::layout_box_tree::{BoxEdges, FragmentText, LayoutBox};

/// One box with a relative rectangle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fragment {
    node: SnapshotId,
    content: Rect,
    edges: BoxEdges,
    intrinsic_size: IntrinsicSize,
    children: ChildIds,
    text: Option<FragmentText>,
}

impl Fragment {
    pub const fn new(
        node: SnapshotId,
        content: Rect,
        edges: BoxEdges,
        intrinsic_size: IntrinsicSize,
        children: ChildIds,
    ) -> Self {
        Self {
            node,
            content,
            edges,
            intrinsic_size,
            children,
            text: None,
        }
    }

    /// This fragment holding `text` — a text node's share of one line.
    pub fn with_text(self, text: FragmentText) -> Self {
        Self {
            text: Some(text),
            ..self
        }
    }

    /// The left and right edges of this fragment's margin box.
    const fn horizontal_extent(&self) -> Extent {
        let margin = self.edges.margin();
        let border = self.edges.border();
        let padding = self.edges.padding();
        let leading = margin
            .left()
            .saturating_add(border.left())
            .saturating_add(padding.left());
        let trailing = margin
            .right()
            .saturating_add(border.right())
            .saturating_add(padding.right());
        Extent {
            left: self.content.min_x().saturating_sub(leading),
            right: self.content.max_x().saturating_add(trailing),
        }
    }

    /// This fragment as a layout box, moved by `offset`.
    fn placed_at(&self, offset: Offset) -> LayoutBox {
        let origin = Point::new(
            self.content.min_x().saturating_add(offset.horizontal),
            self.content.min_y().saturating_add(offset.vertical),
        );
        let laid_out = LayoutBox::new(
            self.node,
            Rect::new(origin, self.content.size()),
            self.edges,
            self.intrinsic_size,
            self.children.clone(),
        );
        let Some(text) = self.text.clone() else {
            return laid_out;
        };
        laid_out.with_text(text)
    }
}

/// A run of fragments in document order. A first-class collection — no public
/// `Vec` crosses a layout seam.
///
/// Stored as a tree of runs, each with the offset its caller placed it at, so
/// that moving or appending a run costs the same however deep it is: offsets
/// are added up once, in [`Fragments::to_boxes`] (issue #167). Nested runs are
/// shared, which keeps a clone (the layout memo) shallow. Nothing here
/// recurses, dropping included.
#[derive(Clone, Default)]
pub struct Fragments {
    parts: Vec<Part>,
    offset: Offset,
    /// The horizontal extent of the first fragment, and of all the others, in
    /// the coordinates `offset` moves into.
    first: Option<Extent>,
    rest: Option<Extent>,
}

#[derive(Clone)]
enum Part {
    Leaf(Box<Fragment>),
    Run(Rc<Fragments>),
}

#[derive(Clone, Copy, Default)]
struct Offset {
    horizontal: Au,
    vertical: Au,
}

impl Offset {
    const fn plus(self, other: Self) -> Self {
        Self {
            horizontal: self.horizontal.saturating_add(other.horizontal),
            vertical: self.vertical.saturating_add(other.vertical),
        }
    }

    const fn is_zero(self) -> bool {
        self.horizontal.is_zero() && self.vertical.is_zero()
    }
}

/// A left and a right edge.
#[derive(Clone, Copy)]
struct Extent {
    left: Au,
    right: Au,
}

impl Extent {
    const fn shifted(self, by: Au) -> Self {
        Self {
            left: self.left.saturating_add(by),
            right: self.right.saturating_add(by),
        }
    }

    const fn union(self, other: Self) -> Self {
        Self {
            left: self.left.smaller(other.left),
            right: self.right.larger(other.right),
        }
    }
}

const fn merged(left: Option<Extent>, right: Option<Extent>) -> Option<Extent> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.union(right)),
        (only, None) | (None, only) => only,
    }
}

impl fmt::Debug for Fragments {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Fragments").finish_non_exhaustive()
    }
}

impl Fragments {
    pub const fn new() -> Self {
        Self {
            parts: Vec::new(),
            offset: Offset {
                horizontal: Au::ZERO,
                vertical: Au::ZERO,
            },
            first: None,
            rest: None,
        }
    }

    pub fn one(fragment: Fragment) -> Self {
        let mut run = Self::new();
        run.push(fragment);
        run
    }

    pub fn push(&mut self, fragment: Fragment) {
        self.settle();
        self.note(Some(fragment.horizontal_extent()), None);
        self.parts.push(Part::Leaf(Box::new(fragment)));
    }

    pub const fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Appends `other`, keeping both runs in their own order.
    pub fn absorb(&mut self, other: Self) {
        if other.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = other;
            return;
        }
        self.settle();
        self.note(other.first, other.rest);
        self.parts.push(Part::Run(Rc::new(other)));
    }

    /// Every fragment moved by `(horizontal, vertical)`.
    pub fn translated(mut self, horizontal: Au, vertical: Au) -> Self {
        self.offset = self.offset.plus(Offset {
            horizontal,
            vertical,
        });
        self.first = self.first.map(|extent| extent.shifted(horizontal));
        self.rest = self.rest.map(|extent| extent.shifted(horizontal));
        self
    }

    /// Wraps a moved run, so that what is appended next does not move with it.
    fn settle(&mut self) {
        if self.offset.is_zero() {
            return;
        }
        let moved = core::mem::take(self);
        self.first = moved.first;
        self.rest = moved.rest;
        self.parts.push(Part::Run(Rc::new(moved)));
    }

    const fn note(&mut self, first: Option<Extent>, rest: Option<Extent>) {
        if self.first.is_none() {
            self.first = first;
            self.rest = merged(self.rest, rest);
            return;
        }
        self.rest = merged(self.rest, merged(first, rest));
    }

    /// How wide a span the margin boxes of every fragment **after the first**
    /// cover — the first of a block result is the box's own fragment, the rest
    /// are what it contains. Zero for a box with nothing inside it.
    pub fn descendant_span(&self) -> Au {
        self.rest
            .map_or(Au::ZERO, |extent| extent.right.saturating_sub(extent.left))
    }

    /// Every fragment at its final place, in document order.
    pub fn to_boxes(&self) -> Vec<LayoutBox> {
        let mut boxes = Vec::new();
        let mut open = vec![(self.parts.iter(), self.offset)];
        while let Some((parts, offset)) = open.last_mut() {
            let offset = *offset;
            match parts.next() {
                None => {
                    open.pop();
                }
                Some(Part::Leaf(fragment)) => boxes.push(fragment.placed_at(offset)),
                Some(Part::Run(run)) => open.push((run.parts.iter(), offset.plus(run.offset))),
            }
        }
        boxes
    }
}

impl Drop for Fragments {
    /// Unlinks nested runs one at a time: the derived drop would recurse once
    /// per level of nesting.
    fn drop(&mut self) {
        let mut pending = core::mem::take(&mut self.parts);
        while let Some(part) = pending.pop() {
            let Part::Run(run) = part else {
                continue;
            };
            if let Some(mut run) = Rc::into_inner(run) {
                pending.append(&mut run.parts);
            }
        }
    }
}

/// A rectangle at `origin` sized `width × height`, saturating an unrepresentable
/// size to empty rather than refusing to lay the box out at all.
pub fn rect_at(origin: Point, width: Au, height: Au) -> Rect {
    let size = Size::new(width.larger(Au::ZERO), height.larger(Au::ZERO));
    Rect::new(origin, size.unwrap_or(Size::EMPTY))
}
