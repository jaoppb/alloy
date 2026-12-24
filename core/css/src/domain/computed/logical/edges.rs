//! [`LogicalEdges`] — flow-relative box edges (margin, padding, border-width)
//! along the block and inline dimensions (CSS Logical Properties L1 §4).

use crate::domain::computed::edges::LengthEdges;
use crate::domain::computed::sizing::Sizing;
use crate::domain::length::Length;

use super::mapping::WritingContext;
use super::side::{LogicalSide, PhysicalSide};

/// The four logical sides of a box property: block-start, inline-end, block-end, inline-start.
#[allow(clippy::struct_field_names)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LogicalEdges<T = Length> {
    block_start: T,
    inline_end: T,
    block_end: T,
    inline_start: T,
}

impl LogicalEdges {
    /// All four logical sides zero.
    pub const ZERO: Self = Self::uniform(Length::ZERO);
}

impl LogicalEdges<Sizing> {
    /// All four logical margins zero — the initial value, which is not `auto`.
    pub const NO_MARGIN: Self = Self::uniform(Sizing::Fixed(Length::ZERO));
}

impl<T: Copy> LogicalEdges<T> {
    /// Distinct lengths per logical side.
    #[must_use]
    pub const fn new(block_start: T, inline_end: T, block_end: T, inline_start: T) -> Self {
        Self {
            block_start,
            inline_end,
            block_end,
            inline_start,
        }
    }

    /// The same length on every logical side.
    #[must_use]
    pub const fn uniform(length: T) -> Self {
        Self::new(length, length, length, length)
    }

    /// Axial logical edges: block axis sides equal, inline axis sides equal.
    #[must_use]
    pub const fn from_axes(block: T, inline: T) -> Self {
        Self::new(block, inline, block, inline)
    }

    #[must_use]
    pub const fn block_start(self) -> T {
        self.block_start
    }
    #[must_use]
    pub const fn inline_end(self) -> T {
        self.inline_end
    }
    #[must_use]
    pub const fn block_end(self) -> T {
        self.block_end
    }
    #[must_use]
    pub const fn inline_start(self) -> T {
        self.inline_start
    }

    #[must_use]
    pub const fn with_block_start(self, length: T) -> Self {
        Self {
            block_start: length,
            ..self
        }
    }
    #[must_use]
    pub const fn with_block_end(self, length: T) -> Self {
        Self {
            block_end: length,
            ..self
        }
    }
    #[must_use]
    pub const fn with_inline_start(self, length: T) -> Self {
        Self {
            inline_start: length,
            ..self
        }
    }
    #[must_use]
    pub const fn with_inline_end(self, length: T) -> Self {
        Self {
            inline_end: length,
            ..self
        }
    }

    /// This quartet with the length on `side` replaced.
    #[must_use]
    pub const fn with_side(self, side: LogicalSide, length: T) -> Self {
        match side {
            LogicalSide::BlockStart => self.with_block_start(length),
            LogicalSide::BlockEnd => self.with_block_end(length),
            LogicalSide::InlineStart => self.with_inline_start(length),
            LogicalSide::InlineEnd => self.with_inline_end(length),
        }
    }

    /// The length on the physical side of `edges` that `side` maps to in
    /// `context` — the read half of [`Self::apply_to_physical`]. A logical
    /// property and its physical counterpart share one computed value (CSS
    /// Logical L1 §4), so this is what `inherit` and `initial` read.
    #[must_use]
    pub const fn read_from_physical(
        context: WritingContext,
        edges: LengthEdges<T>,
        side: LogicalSide,
    ) -> T {
        match context.map_side(side) {
            PhysicalSide::Top => edges.top(),
            PhysicalSide::Right => edges.right(),
            PhysicalSide::Bottom => edges.bottom(),
            PhysicalSide::Left => edges.left(),
        }
    }

    /// Updates the single physical side that corresponds to `side` in `context`.
    #[must_use]
    pub const fn apply_to_physical(
        context: WritingContext,
        edges: LengthEdges<T>,
        side: LogicalSide,
        value: T,
    ) -> LengthEdges<T> {
        match context.map_side(side) {
            PhysicalSide::Top => edges.with_top(value),
            PhysicalSide::Right => edges.with_right(value),
            PhysicalSide::Bottom => edges.with_bottom(value),
            PhysicalSide::Left => edges.with_left(value),
        }
    }

    /// Converts this entire logical quartet to physical [`LengthEdges`].
    #[must_use]
    pub const fn to_physical(self, context: WritingContext) -> LengthEdges<T> {
        let e1 = Self::apply_to_physical(
            context,
            LengthEdges::uniform(self.block_start),
            LogicalSide::BlockStart,
            self.block_start,
        );
        let e2 = Self::apply_to_physical(context, e1, LogicalSide::BlockEnd, self.block_end);
        let e3 = Self::apply_to_physical(context, e2, LogicalSide::InlineStart, self.inline_start);
        Self::apply_to_physical(context, e3, LogicalSide::InlineEnd, self.inline_end)
    }
}
