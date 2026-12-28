//! The three values every formatting context of v0.5 B4 speaks:
//! [`LayoutContext`] (what it may read), [`BlockInput`] (what its caller
//! decided for it) and [`BlockResult`] / [`ContentFlow`] (what it answers).
//!
//! Grouping the inputs is not decoration: a formatting context needs a
//! containing block, an inherited font size and — for a flex item — a forced
//! main size, and four positional arguments of the same type are four chances
//! to swap two of them.

use core::cell::RefCell;
use std::collections::BTreeMap;

use graphics::{Au, FaceMetrics};

use crate::application::ports::{NaturalSizes, TextMeasurer};
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::{CssError, CssStage};
use crate::domain::font_context::{ElementFontSize, FontContext};
use crate::domain::layout_box_tree::BoxEdges;
use crate::domain::replaced::ReplacedResource;
use crate::domain::styled_tree::{StyledNode, StyledTree};
use crate::domain::text::{ComputedText, ShapedText, TextRun};
use crate::infrastructure::layout::fragment::Fragments;
use crate::infrastructure::layout::intrinsic::Widths;
use crate::infrastructure::layout::margin_collapse::{CollapsedMargin, MarginFlow};

/// Everything a formatting context may read: the tree it is laying out, the
/// text measurer and the replaced elements' resources behind their ports — plus
/// the two memos layout keeps: the intrinsic widths already measured
/// (`intrinsic.rs`, issue #441) and the boxes already laid out for a flex
/// container or a shrink-to-fit (see `driver`, issue #165).
pub struct LayoutContext<'tree, M> {
    styled: &'tree StyledTree,
    measurer: &'tree M,
    natural_sizes: &'tree dyn NaturalSizes,
    widths: RefCell<BTreeMap<SnapshotId, Widths>>,
    items: RefCell<BTreeMap<ItemKey, BlockResult>>,
    faces: RefCell<BTreeMap<SnapshotId, FaceMetrics>>,
}

/// Everything a flex item's, or a shrink-to-fit box's, layout depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemKey {
    node: SnapshotId,
    containing_width: Au,
    containing_height: Option<Au>,
    parent_font_size: Au,
    forced_content_width: Option<Au>,
    forced_content_height: Option<Au>,
    declared_height: DeclaredHeight,
}

/// Whether a box is laid out with the `height` it declares, or as if that were
/// `auto` — how a flex container asks how tall an item's content is when the
/// height plays no part in the item's flex basis (CSS Flexbox L1 §9.2 step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeclaredHeight {
    Applied,
    Ignored,
}

/// Whether a box's own result depends on its containing block's height — only a
/// percentage `top` / `bottom` offset does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainingHeight {
    Read,
    Ignored,
}

impl ItemKey {
    pub fn new(node: SnapshotId, input: BlockInput, height: ContainingHeight) -> Self {
        Self {
            node,
            containing_width: input.containing_width(),
            containing_height: input
                .containing_height()
                .filter(|_| height == ContainingHeight::Read),
            parent_font_size: input.parent_font_size(),
            forced_content_width: input.forced_content_width(),
            forced_content_height: input.forced_content_height(),
            declared_height: input.declared_height(),
        }
    }
}

impl<'tree, M: TextMeasurer> LayoutContext<'tree, M> {
    pub const fn new(
        styled: &'tree StyledTree,
        measurer: &'tree M,
        natural_sizes: &'tree dyn NaturalSizes,
    ) -> Self {
        Self {
            styled,
            measurer,
            natural_sizes,
            widths: RefCell::new(BTreeMap::new()),
            items: RefCell::new(BTreeMap::new()),
            faces: RefCell::new(BTreeMap::new()),
        }
    }

    /// What the lengths of a box set at `element` resolve against. The root
    /// size is one per tree, so it never enters a memo key.
    pub const fn fonts(&self, element: Au) -> FontContext {
        FontContext::new(ElementFontSize::new(element), self.styled.root_font_size())
    }

    /// The intrinsic widths measured for `node`.
    pub fn widths(&self, node: SnapshotId) -> Option<Widths> {
        let widths = self.widths.try_borrow().ok()?;
        widths.get(&node).copied()
    }

    /// Records what `node` measured to — how a measuring frame answers the
    /// frame that asked for it, so no borrow is held across the two.
    pub fn remember_widths(&self, node: SnapshotId, measured: Widths) {
        let Ok(mut widths) = self.widths.try_borrow_mut() else {
            return;
        };
        widths.insert(node, measured);
    }

    /// The result remembered for a flex item laid out under `key`.
    pub fn remembered_item(&self, key: ItemKey) -> Option<BlockResult> {
        let items = self.items.try_borrow().ok()?;
        items.get(&key).cloned()
    }

    /// Remembers what a flex item laid out to under `key`; like the fit memo,
    /// never a source of truth.
    pub fn remember_item(&self, key: ItemKey, result: &BlockResult) {
        let Ok(mut items) = self.items.try_borrow_mut() else {
            return;
        };
        items.insert(key, result.clone());
    }

    /// The styled node behind `id`, or the typed error for a dangling id.
    pub fn node(&self, id: SnapshotId) -> Result<&'tree StyledNode, CssError> {
        self.styled
            .node(id)
            .ok_or_else(|| CssError::missing_computed_style(CssStage::Layout, id))
    }

    /// What has become of the resource behind the replaced element `node`,
    /// through the port — layout never sees where it is kept (issue #83).
    pub fn resource_of(&self, node: SnapshotId) -> ReplacedResource {
        self.natural_sizes.resource_of(node)
    }

    /// The metrics of the face the element `node` is set in, `text` being its
    /// style: what its struts are made of, asked once per element.
    pub fn face_of(&self, node: SnapshotId, text: &ComputedText) -> Result<FaceMetrics, CssError> {
        let known = self.faces.try_borrow().ok();
        if let Some(face) = known.and_then(|faces| faces.get(&node).copied()) {
            return Ok(face);
        }
        let face = self.measure("", text)?.metrics();
        if let Ok(mut faces) = self.faces.try_borrow_mut() {
            faces.insert(node, face);
        }
        Ok(face)
    }

    /// The glyphs of `text` set in `style`, through the port — never through
    /// a font type.
    pub fn measure(&self, text: &str, style: &ComputedText) -> Result<ShapedText, CssError> {
        self.measurer.measure(&TextRun::new(text), style)
    }
}

/// The containing block a box is laid out against (CSS 2.1 §10.1): its width
/// is always definite in this engine; its height only when the parent's own
/// height does not depend on its content (a declared or forced height, or the
/// viewport for the root).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainingBlock {
    width: Au,
    height: Option<Au>,
}

impl ContainingBlock {
    pub const fn new(width: Au, height: Option<Au>) -> Self {
        Self { width, height }
    }

    pub const fn width(self) -> Au {
        self.width
    }

    pub const fn height(self) -> Option<Au> {
        self.height
    }
}

/// What a caller decided before asking for a box.
#[derive(Clone, Copy, Debug)]
pub struct BlockInput {
    containing: ContainingBlock,
    parent_font_size: Au,
    forced_content_height: Option<Au>,
    forced_content_width: Option<Au>,
    declared_height: DeclaredHeight,
}

impl BlockInput {
    pub const fn new(containing: ContainingBlock, parent_font_size: Au) -> Self {
        Self {
            containing,
            parent_font_size,
            forced_content_height: None,
            forced_content_width: None,
            declared_height: DeclaredHeight::Applied,
        }
    }

    /// The same input with the box's own `height` read as `auto`.
    pub const fn without_declared_height(self) -> Self {
        Self {
            declared_height: DeclaredHeight::Ignored,
            ..self
        }
    }

    /// The same input with a different inherited font size — what an inline
    /// formatting context does as it descends through inline boxes that set
    /// their own `font-size` before reaching an atomic inline (CSS 2.1 §9.2.4).
    pub const fn with_parent_font_size(self, parent_font_size: Au) -> Self {
        Self {
            parent_font_size,
            ..self
        }
    }

    /// The same input with the content height pinned — what a flex container
    /// does to a `column`-direction item once it has resolved the item's main
    /// size, or to a `row`-direction item stretched on the cross axis.
    pub const fn with_forced_content_height(self, height: Au) -> Self {
        Self {
            forced_content_height: Some(height),
            ..self
        }
    }

    /// The same input with the content width pinned — what a `row`-direction
    /// flex container does to an item once flex-basis/grow/shrink have
    /// resolved its main size, overriding whatever `width` the item declared
    /// (CSS Flexbox L1 §7.2: flex-basis and its resolution take priority over
    /// `width` on the main axis).
    pub const fn with_forced_content_width(self, width: Au) -> Self {
        Self {
            forced_content_width: Some(width),
            ..self
        }
    }

    pub const fn containing_width(self) -> Au {
        self.containing.width
    }

    /// The containing block's height, or `None` when it is not definite — in
    /// which case a percentage measured against it behaves as `auto`
    /// (CSS 2.1 §10.5, §9.3.2).
    pub const fn containing_height(self) -> Option<Au> {
        self.containing.height
    }

    pub const fn parent_font_size(self) -> Au {
        self.parent_font_size
    }

    pub const fn forced_content_height(self) -> Option<Au> {
        self.forced_content_height
    }

    pub const fn forced_content_width(self) -> Option<Au> {
        self.forced_content_width
    }

    pub const fn declared_height(self) -> DeclaredHeight {
        self.declared_height
    }
}

/// One laid-out block-level box: how tall it is, what margins escape it, and
/// its fragments **relative to its own border-box origin**.
#[derive(Clone)]
pub struct BlockResult {
    size: BorderBoxSize,
    edges: BoxEdges,
    top_margin: CollapsedMargin,
    bottom_margin: CollapsedMargin,
    flow: MarginFlow,
    fragments: Fragments,
    natural_height: Au,
    first_baseline: Option<Au>,
}

/// A border-box extent — the pair every formatting context reads back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderBoxSize {
    width: Au,
    height: Au,
}

impl BorderBoxSize {
    pub const fn new(width: Au, height: Au) -> Self {
        Self { width, height }
    }

    pub const fn width(self) -> Au {
        self.width
    }

    pub const fn height(self) -> Au {
        self.height
    }
}

impl BlockResult {
    pub const fn new(
        size: BorderBoxSize,
        edges: BoxEdges,
        margins: (CollapsedMargin, CollapsedMargin),
        flow: MarginFlow,
        fragments: Fragments,
    ) -> Self {
        let (top_margin, bottom_margin) = margins;
        Self {
            size,
            edges,
            top_margin,
            bottom_margin,
            flow,
            fragments,
            natural_height: Au::ZERO,
            first_baseline: None,
        }
    }

    /// The same result recording the content height the box would have with no
    /// declared or forced height.
    pub const fn with_natural_height(mut self, height: Au) -> Self {
        self.natural_height = height;
        self
    }

    /// The same result, knowing the baseline of its first line from the top
    /// of its border box.
    pub const fn with_first_baseline(mut self, baseline: Option<Au>) -> Self {
        self.first_baseline = baseline;
        self
    }

    pub const fn first_baseline(&self) -> Option<Au> {
        self.first_baseline
    }

    /// The content height the box's content asks for.
    pub const fn natural_height(&self) -> Au {
        self.natural_height
    }

    /// The border-box height.
    pub const fn height(&self) -> Au {
        self.size.height()
    }

    pub const fn edges(&self) -> BoxEdges {
        self.edges
    }

    /// The border-box width plus this box's horizontal margins.
    pub const fn outer_width(&self) -> Au {
        let margin = self.edges.margin();
        self.size.width().saturating_add(margin.horizontal())
    }

    /// The border-box height plus this box's vertical margins.
    pub const fn outer_height(&self) -> Au {
        let margin = self.edges.margin();
        self.size.height().saturating_add(margin.vertical())
    }

    pub const fn top_margin(&self) -> CollapsedMargin {
        self.top_margin
    }

    pub const fn bottom_margin(&self) -> CollapsedMargin {
        self.bottom_margin
    }

    pub const fn flow(&self) -> MarginFlow {
        self.flow
    }

    pub fn into_fragments(self) -> Fragments {
        self.fragments
    }

    /// Returns a new result with every fragment translated by `(dx, dy)`.
    ///
    /// Used by [`crate::infrastructure::layout::block`] to apply the visual
    /// offset of `position: relative` after normal-flow placement. The box
    /// still occupies its normal-flow space (size and margins are unchanged);
    /// only the paint position shifts (CSS Positioned Layout L3 §4.3).
    pub fn with_relative_offset(self, dx: Au, dy: Au) -> Self {
        Self {
            fragments: self.fragments.translated(dx, dy),
            ..self
        }
    }
}

/// What a formatting context makes of a box's children: their total height,
/// their fragments **relative to the content-box origin**, and the margins that
/// escape at either end.
pub struct ContentFlow {
    height: Au,
    fragments: Fragments,
    leading_margin: CollapsedMargin,
    trailing_margin: CollapsedMargin,
    flow: MarginFlow,
    holds: Holds,
    first_baseline: Option<Au>,
}

/// What a flow's fragments are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    Boxes,
    /// Only the marks of empty inline boxes: no line box.
    Marks,
}

impl ContentFlow {
    pub const fn new(height: Au, fragments: Fragments) -> Self {
        Self {
            height,
            fragments,
            leading_margin: CollapsedMargin::ZERO,
            trailing_margin: CollapsedMargin::ZERO,
            flow: MarginFlow::Separated,
            holds: Holds::Boxes,
            first_baseline: None,
        }
    }

    /// An empty flow — a box with no in-flow children, whose own margins may
    /// therefore adjoin each other.
    pub const fn empty() -> Self {
        Self {
            height: Au::ZERO,
            fragments: Fragments::new(),
            leading_margin: CollapsedMargin::ZERO,
            trailing_margin: CollapsedMargin::ZERO,
            flow: MarginFlow::CollapsesThrough,
            holds: Holds::Boxes,
            first_baseline: None,
        }
    }

    /// A run that placed only marks, at its own top.
    pub fn marks(fragments: Fragments) -> Self {
        Self {
            holds: Holds::Marks,
            ..Self::new(Au::ZERO, fragments)
        }
    }

    /// The same flow, knowing the baseline of its first line from its top.
    pub const fn with_first_baseline(mut self, baseline: Option<Au>) -> Self {
        self.first_baseline = baseline;
        self
    }

    /// The baseline of the first line box in the flow, or `None` when it has
    /// no line — what a list item's marker aligns with (issue #71).
    pub const fn first_baseline(&self) -> Option<Au> {
        self.first_baseline
    }

    pub fn is_marks_only(&self) -> bool {
        self.holds == Holds::Marks
    }

    pub fn with_margins(
        self,
        leading_margin: CollapsedMargin,
        trailing_margin: CollapsedMargin,
    ) -> Self {
        Self {
            leading_margin,
            trailing_margin,
            ..self
        }
    }

    pub fn with_flow(self, flow: MarginFlow) -> Self {
        Self { flow, ..self }
    }

    pub const fn height(&self) -> Au {
        self.height
    }

    pub const fn leading_margin(&self) -> CollapsedMargin {
        self.leading_margin
    }

    pub const fn trailing_margin(&self) -> CollapsedMargin {
        self.trailing_margin
    }

    pub const fn flow(&self) -> MarginFlow {
        self.flow
    }

    /// Whether this flow placed nothing at all: no height and no fragment —
    /// a run of line boxes that held no line box.
    pub const fn is_vacant(&self) -> bool {
        self.height.is_zero() && self.fragments.is_empty()
    }

    pub fn into_fragments(self) -> Fragments {
        self.fragments
    }
}
