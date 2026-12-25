//! [`BoxMetrics`] — one node's three edges and its two axes, resolved from
//! author lengths to computed [`Au`] (v0.5 B4, step 1 of the phase).
//!
//! This is the only place `box-sizing` is read: a `border-box` declaration is
//! turned into the **content** size the rest of the engine works in, so no
//! formatting context has to remember which convention the author used
//! (CSS Box Sizing L3 §5).

use graphics::Au;

use crate::domain::computed::edges::{LengthEdges, MarginEdges};
use crate::domain::computed::sizing::{BoxSizing, Sizing};
use crate::domain::computed::style::ComputedStyle;
use crate::domain::computed::visual::{BorderStyle, BorderStyleEdges};
use crate::domain::error::{CssError, CssStage};
use crate::domain::font_context::FontContext;
use crate::domain::layout_box_tree::{BoxEdges, EdgeSizes};
use crate::domain::length::Length;
use crate::domain::limits::{Limits, SizeLimits};

/// The CSS `initial` computed `font-size`, `16px`, as an [`Au`].
pub const DEFAULT_FONT_SIZE: Au = match Au::from_whole_px(16) {
    Some(size) => size,
    None => Au::ZERO,
};

/// The resolved box of one node, before its position is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxMetrics {
    edges: BoxEdges,
    width: Option<Au>,
    height: Option<Au>,
    limits: SizeLimits,
    /// The sides whose margin is `auto`; `edges` has those at zero until a
    /// formatting context gives them their share.
    auto_margins: LengthEdges<bool>,
}

impl BoxMetrics {
    pub const fn edges(self) -> BoxEdges {
        self.edges
    }

    /// The declared **content** width, or `None` for `width: auto`.
    pub const fn width(self) -> Option<Au> {
        self.width
    }

    /// The declared **content** height, or `None` for `height: auto` and for a
    /// percentage against an indefinite containing block.
    pub const fn height(self) -> Option<Au> {
        self.height
    }

    /// The used `min-*` / `max-*` boundaries of the content box.
    pub const fn limits(self) -> SizeLimits {
        self.limits
    }

    /// The declared content height, clamped by `min-height` / `max-height`.
    pub fn used_height(self) -> Option<Au> {
        self.height.map(|height| self.limits.height.clamp(height))
    }

    /// The same box with its declared `height` read as `auto`.
    pub const fn without_height(self) -> Self {
        Self {
            height: None,
            ..self
        }
    }

    /// Which margins are `auto`.
    pub const fn auto_margins(self) -> LengthEdges<bool> {
        self.auto_margins
    }

    /// A block-level box in normal flow, `content_width` wide inside a
    /// containing block `available` wide: its `auto` side margins share the
    /// space left over, centring it when both are (CSS 2.2 §10.3.3). Vertical
    /// `auto` margins stay zero (§10.6.3).
    pub fn with_auto_margins_filled(self, available: Au, content_width: Au) -> Self {
        let margin = self.edges.margin();
        let free = available
            .saturating_sub(self.border_box_width(content_width))
            .saturating_sub(margin.horizontal())
            .larger(Au::ZERO);
        let auto = self.auto_margins();
        let (left, right) = match (auto.left(), auto.right()) {
            (false, false) => return self,
            (true, false) => (free, margin.right()),
            (false, true) => (margin.left(), free),
            (true, true) => {
                let half = Au::from_raw(free.raw().checked_div(2).unwrap_or(0));
                (half, free.saturating_sub(half))
            }
        };
        let used = EdgeSizes::new(margin.top(), right, margin.bottom(), left);
        Self {
            edges: BoxEdges::new(used, self.edges.border(), self.edges.padding()),
            ..self
        }
    }

    /// Border plus padding on the horizontal axis — the difference between a
    /// content box and a border box.
    pub const fn inner_horizontal(self) -> Au {
        let border = self.edges.border();
        let padding = self.edges.padding();
        border.horizontal().saturating_add(padding.horizontal())
    }

    /// Border plus padding on the vertical axis.
    pub const fn inner_vertical(self) -> Au {
        let border = self.edges.border();
        let padding = self.edges.padding();
        border.vertical().saturating_add(padding.vertical())
    }

    /// The content width this box uses inside a containing block `available`
    /// wide: [`Self::unclamped_width_within`] under `min-width` / `max-width`.
    pub const fn content_width_within(self, available: Au) -> Au {
        self.limits
            .width
            .clamp(self.unclamped_width_within(available))
    }

    /// The declared width when there is one, otherwise everything left after
    /// the three edges.
    pub const fn unclamped_width_within(self, available: Au) -> Au {
        let Some(declared) = self.width else {
            return available
                .saturating_sub(self.edges.horizontal())
                .larger(Au::ZERO);
        };
        declared
    }

    /// The border-box width this box occupies, given its content width.
    pub const fn border_box_width(self, content_width: Au) -> Au {
        content_width.saturating_add(self.inner_horizontal())
    }

    /// The border-box height this box occupies, given its content height.
    pub const fn border_box_height(self, content_height: Au) -> Au {
        content_height.saturating_add(self.inner_vertical())
    }
}

/// The computed `font-size` of `style` in [`Au`], falling back to the initial
/// `16px` when the author wrote a magnitude with no correct reading.
pub fn font_size_of(style: &ComputedStyle, inherited: FontContext) -> Au {
    style.font_size_au(inherited).unwrap_or(DEFAULT_FONT_SIZE)
}

/// Resolves every box property of `style` against a containing block
/// `container_width` wide.
pub fn resolve(
    style: &ComputedStyle,
    fonts: FontContext,
    container_width: Au,
) -> Result<BoxMetrics, CssError> {
    let margins = style.margin();
    let margin = edges_of(without_auto(margins), fonts, container_width, "margin")?;
    let raw_border = edges_of(style.border(), fonts, container_width, "border-width")?;
    let border = apply_border_styles(raw_border, style.visual().border_styles());
    let padding = edges_of(style.padding(), fonts, container_width, "padding")?;
    let edges = BoxEdges::new(margin, border, padding);
    let declared_width = style.width().resolve(fonts, container_width);
    let declared_height = definite_height(style, fonts);
    let limits = SizeLimits {
        width: width_limits(style, fonts, edges, Some(container_width)),
        height: height_limits(style, fonts, edges),
    };
    Ok(BoxMetrics {
        edges,
        width: declared_width.map(|width| content_from(style, width, edges, Axis::Horizontal)),
        height: declared_height.map(|height| content_from(style, height, edges, Axis::Vertical)),
        limits,
        auto_margins: LengthEdges::new(
            margins.top().is_auto(),
            margins.right().is_auto(),
            margins.bottom().is_auto(),
            margins.left().is_auto(),
        ),
    })
}

/// The margins with `auto` as zero.
const fn without_auto(margins: MarginEdges) -> LengthEdges {
    const fn length(margin: Sizing) -> Length {
        match margin {
            Sizing::Fixed(length) => length,
            _ => Length::ZERO,
        }
    }
    LengthEdges::new(
        length(margins.top()),
        length(margins.right()),
        length(margins.bottom()),
        length(margins.left()),
    )
}

/// `min-width` / `max-width` as content sizes. A percentage resolves against
/// `basis`, and behaves as no boundary when there is none — while intrinsic
/// widths are being computed.
pub fn width_limits(
    style: &ComputedStyle,
    fonts: FontContext,
    edges: BoxEdges,
    basis: Option<Au>,
) -> Limits {
    let constraints = style.constraints();
    let resolve = |sizing| {
        boundary(sizing, fonts, basis)
            .map(|length| content_from(style, length, edges, Axis::Horizontal))
    };
    Limits::new(
        resolve(constraints.min_width()).unwrap_or(Au::ZERO),
        resolve(constraints.max_width()),
    )
}

/// `min-height` / `max-height` as content sizes. A percentage behaves as no
/// boundary, even against a definite containing block height, which CSS 2.2
/// §10.7 would resolve it against (#195).
fn height_limits(style: &ComputedStyle, fonts: FontContext, edges: BoxEdges) -> Limits {
    let constraints = style.constraints();
    let resolve = |sizing| {
        boundary(sizing, fonts, None)
            .map(|length| content_from(style, length, edges, Axis::Vertical))
    };
    Limits::new(
        resolve(constraints.min_height()).unwrap_or(Au::ZERO),
        resolve(constraints.max_height()),
    )
}

/// A `min-*` / `max-*` value as a length; `None` for `auto` / `none`.
fn boundary(sizing: Sizing, fonts: FontContext, basis: Option<Au>) -> Option<Au> {
    let Sizing::Fixed(length) = sizing else {
        return None;
    };
    let reference = if length.is_percentage() {
        basis?
    } else {
        Au::ZERO
    };
    length.resolve_to_au(fonts, reference)
}

const fn used_border_width(width: Au, style: BorderStyle) -> Au {
    if style.is_none_or_hidden() {
        return Au::ZERO;
    }
    width
}

const fn apply_border_styles(raw: EdgeSizes, styles: BorderStyleEdges) -> EdgeSizes {
    EdgeSizes::new(
        used_border_width(raw.top(), styles.top()),
        used_border_width(raw.right(), styles.right()),
        used_border_width(raw.bottom(), styles.bottom()),
        used_border_width(raw.left(), styles.left()),
    )
}

/// Which axis a declared size lies on — the two `box-sizing` subtractions
/// differ only in which pair of edges they take out.
#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

/// A declared size turned into a **content** size, honouring `box-sizing`.
fn content_from(style: &ComputedStyle, declared: Au, edges: BoxEdges, axis: Axis) -> Au {
    if style.box_sizing() == BoxSizing::ContentBox {
        return declared;
    }
    declared
        .saturating_sub(inner_of(edges, axis))
        .larger(Au::ZERO)
}

const fn inner_of(edges: BoxEdges, axis: Axis) -> Au {
    let border = edges.border();
    let padding = edges.padding();
    match axis {
        Axis::Horizontal => border.horizontal().saturating_add(padding.horizontal()),
        Axis::Vertical => border.vertical().saturating_add(padding.vertical()),
    }
}

/// A `height` that layout can use: a percentage resolves against the containing
/// block's height, and this engine never has a definite one to offer, so CSS
/// 2.1 §10.5's rule applies and the percentage computes to `auto`.
fn definite_height(style: &ComputedStyle, fonts: FontContext) -> Option<Au> {
    let Sizing::Fixed(length) = style.height() else {
        return None;
    };
    if length.is_percentage() {
        return None;
    }
    length.resolve_to_au(fonts, Au::ZERO)
}

fn edges_of(
    edges: LengthEdges,
    fonts: FontContext,
    container: Au,
    property: &'static str,
) -> Result<EdgeSizes, CssError> {
    resolved_edges(edges, fonts, container).ok_or_else(|| non_finite(property))
}

fn resolved_edges(edges: LengthEdges, fonts: FontContext, container: Au) -> Option<EdgeSizes> {
    Some(EdgeSizes::new(
        edges.top().resolve_to_au(fonts, container)?,
        edges.right().resolve_to_au(fonts, container)?,
        edges.bottom().resolve_to_au(fonts, container)?,
        edges.left().resolve_to_au(fonts, container)?,
    ))
}

fn non_finite(property: &'static str) -> CssError {
    CssError::unsupported(
        CssStage::Layout,
        format!("non-finite length in `{property}`"),
    )
}
