//! `position: relative`: the visual offset applied after normal-flow placement
//! (CSS 2.1 §9.4.3).

use graphics::Au;

use crate::application::ports::TextMeasurer;
use crate::domain::computed::logical::Direction;
use crate::domain::computed::position::PositionType;
use crate::domain::computed::sizing::Sizing;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::font_context::FontContext;
use crate::domain::length::Length;
use crate::domain::styled_tree::StyledNode;
use crate::infrastructure::layout::context::{BlockInput, BlockResult, LayoutContext};

/// The `direction` of `node`'s containing block — its parent's — which decides
/// the horizontal inset of `position: relative` (CSS 2.1 §9.4.3). The root,
/// with no styled parent, falls back to its own.
pub(super) fn containing_direction<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Direction {
    let parent_style = node
        .parent()
        .and_then(|parent| context.node(parent).ok())
        .map_or_else(|| node.style(), StyledNode::style);
    parent_style.logical().context().direction()
}

/// What a relative offset is measured against: the box's font sizes (for
/// `em` and `rem`), its containing block's direction and its containing block's size.
#[derive(Clone, Copy)]
pub(super) struct RelativeFrame {
    fonts: FontContext,
    direction: Direction,
    input: BlockInput,
}

impl RelativeFrame {
    pub(super) const fn new(fonts: FontContext, direction: Direction, input: BlockInput) -> Self {
        Self {
            fonts,
            direction,
            input,
        }
    }

    /// Which horizontal inset wins when both are set: `left` in `ltr`,
    /// `right` in `rtl` (CSS 2.1 §9.4.3).
    const fn horizontal_precedence(self) -> InsetPrecedence {
        match self.direction {
            Direction::Rtl => InsetPrecedence::EndWins,
            Direction::Ltr => InsetPrecedence::StartWins,
        }
    }
}

/// Applies the visual offset of `position: relative` to a laid-out result.
///
/// A relatively-positioned box keeps its normal-flow position for purposes of
/// margin collapse and sibling layout; only its paint rect shifts (CSS 2.1
/// §9.4.3, CSS Positioned Layout L3 §3.4). When every inset is `auto` — the
/// common case — this is a no-op.
pub(super) fn apply_relative_insets(
    style: &ComputedStyle,
    frame: RelativeFrame,
    result: BlockResult,
) -> BlockResult {
    let position = style.position();
    if position.position() != PositionType::Relative {
        return result;
    }
    let horizontal = Opposed::new(position.left(), position.right());
    let dx = relative_offset(
        horizontal,
        frame.horizontal_precedence(),
        frame.fonts,
        Some(frame.input.containing_width()),
    );
    let vertical = Opposed::new(position.top(), position.bottom());
    let dy = relative_offset(
        vertical,
        InsetPrecedence::StartWins,
        frame.fonts,
        frame.input.containing_height(),
    );
    result.with_relative_offset(dx, dy)
}

/// The two insets of one axis: `left`/`right` or `top`/`bottom`.
#[derive(Clone, Copy)]
struct Opposed {
    start: Sizing,
    end: Sizing,
}

impl Opposed {
    const fn new(start: Sizing, end: Sizing) -> Self {
        Self { start, end }
    }
}

/// Which of two non-`auto` opposing insets decides the offset.
#[derive(Clone, Copy)]
enum InsetPrecedence {
    /// `left` / `top`: always so vertically, and horizontally in `ltr`.
    StartWins,
    /// `right`: horizontally in `rtl`.
    EndWins,
}

/// CSS 2.1 §9.4.3: the start inset (`left` / `top`) moves the box by its own
/// value and the end inset (`right` / `bottom`) by minus its value; when only
/// one is set it decides, when both are set `precedence` does, and both
/// `auto` leaves the box in place.
fn relative_offset(
    insets: Opposed,
    precedence: InsetPrecedence,
    fonts: FontContext,
    basis: Option<Au>,
) -> Au {
    let start = resolve_inset(insets.start, fonts, basis);
    let end = resolve_inset(insets.end, fonts, basis).map(|offset| Au::ZERO.saturating_sub(offset));
    let offset = match precedence {
        InsetPrecedence::StartWins => start.or(end),
        InsetPrecedence::EndWins => end.or(start),
    };
    offset.unwrap_or(Au::ZERO)
}

/// Resolves one inset to an [`Au`] offset, or `None` when it behaves as `auto`.
///
/// A percentage resolves against `basis` — the containing block's width for
/// `left` / `right`, its height for `top` / `bottom` (CSS 2.1 §9.3.2) — and
/// against an indefinite height it computes to `auto`.
fn resolve_inset(sizing: Sizing, fonts: FontContext, basis: Option<Au>) -> Option<Au> {
    let Sizing::Fixed(length) = sizing else {
        return None;
    };
    let reference = percentage_basis(length, basis)?;
    length.resolve_to_au(fonts, reference)
}

/// What a length's percentage is measured against: `basis` itself, which a
/// percentage needs to be definite; any other length ignores it.
fn percentage_basis(length: Length, basis: Option<Au>) -> Option<Au> {
    if length.is_percentage() {
        return basis;
    }
    Some(basis.unwrap_or(Au::ZERO))
}
