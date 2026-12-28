//! [`paint_box_tree`] — walks a [`LayoutBoxTree`] in document order, emitting
//! declarative [`DisplayList`] commands into a [`DisplayListBuilder`].
//!
//! `opacity` and `overflow` bracket a box's whole subtree with
//! `PushOpacity`/`PushClip` pairs (#55, `paint_scopes`).
//!
//! ADR-0010: paint lives in `alloy::application::paint`, keeping `core/css` and
//! `core/graphics` decoupled.

use browser::image_id_of;
use css::domain::color::CssColor;
use css::domain::computed::visual::{BorderColorEdges, BorderStyle, BorderStyleEdges};
use css::{
    EdgeSizes, ElementFontSize, FontContext, IntrinsicSize, LayoutBox, LayoutBoxTree, MarkerKind,
    NaturalSize, RootFontSize, StyledNode, StyledTree,
};
use graphics::{
    Au, Color, DisplayListBuilder, FontProvider, GraphicsError, Point, Px, PxRect, Rect, Size,
};

use crate::application::decoration::{DecoratingBoxes, DecorationKind, LineSpan};
use crate::application::marker_paint::paint_marker;
use crate::application::overflow_clip::OverflowClips;
use crate::application::paint_scopes::PaintScopes;

/// Paints all boxes in document order to the display list builder. `fonts` is
/// the provider the text was measured with: decorations take their position
/// and thickness from it.
pub fn paint_box_tree<F: FontProvider + ?Sized>(
    box_tree: &LayoutBoxTree,
    styled_tree: &StyledTree,
    fonts: &F,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let clips = OverflowClips::new(box_tree, styled_tree);
    let mut scopes = PaintScopes::new(styled_tree);
    let mut decorations = DecoratingBoxes::new(styled_tree, fonts);
    let root_font_size = styled_tree.root_font_size();
    // A list item's clip waits until its outside marker, which it does not
    // cut, is painted (issue #71).
    let mut waiting = None;
    for laid_out in box_tree.boxes_in_document_order() {
        let Some(styled_node) = styled_tree.node(laid_out.node()) else {
            continue;
        };
        if let Some((item, region)) = waiting.filter(|_| !styled_node.is_outside_marker()) {
            scopes.clip(item, region, builder)?;
            waiting = None;
        }
        scopes.enter(styled_node, builder)?;
        paint_single_box(
            laid_out,
            styled_node,
            root_font_size,
            &mut decorations,
            builder,
        )?;
        // The box's decorations are behind it now; what follows is inside it.
        if let (None, Some(region)) = (laid_out.text(), clips.own(laid_out)) {
            let clip = (laid_out.node(), rect_to_px_rect(region));
            if has_outside_marker(styled_node, styled_tree) {
                waiting = Some(clip);
            } else {
                scopes.clip(clip.0, clip.1, builder)?;
            }
        }
    }
    scopes.close_all(builder)
}

fn has_outside_marker(node: &StyledNode, styled_tree: &StyledTree) -> bool {
    node.children()
        .iter()
        .next()
        .and_then(|first| styled_tree.node(first))
        .is_some_and(StyledNode::is_outside_marker)
}

fn paint_single_box<'tree, F: FontProvider + ?Sized>(
    laid_out: &LayoutBox,
    styled_node: &'tree StyledNode,
    root_font_size: RootFontSize,
    decorations: &mut DecoratingBoxes<'tree, F>,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    if !styled_node.style().visibility().is_visible() {
        return Ok(());
    }

    // Text line fragments (DOM text nodes and owned-text lines such as
    // `<input>`, `<select>`, or `<img alt>`) have no box decorations of their
    // own; painting background/outline here would double-paint inside the
    // owning box fragment.
    if laid_out.text().is_some() {
        return paint_text(laid_out, styled_node, decorations, builder);
    }

    if let Some(MarkerKind::Shape(shape)) = styled_node.marker() {
        let color = styled_node.style().color().to_graphics();
        return paint_marker(shape, laid_out.content(), color, builder);
    }

    paint_background(laid_out, styled_node, builder)?;
    paint_borders(laid_out, styled_node, builder)?;
    paint_outline(laid_out, styled_node, root_font_size, builder)?;
    paint_image(laid_out, builder)
}

fn paint_background(
    laid_out: &LayoutBox,
    styled_node: &StyledNode,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let background_color = styled_node.style().background_color().to_graphics();
    if background_color.is_transparent() {
        return Ok(());
    }

    let border_box = laid_out.border_box();
    if border_box.is_empty() {
        return Ok(());
    }

    builder.draw_rect(rect_to_px_rect(border_box), background_color)
}

fn paint_borders(
    laid_out: &LayoutBox,
    styled_node: &StyledNode,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let border_box = laid_out.border_box();
    if border_box.is_empty() {
        return Ok(());
    }

    let border = laid_out.border();
    let text_color = styled_node.style().color();
    let visual = styled_node.style().visual();
    let styles = visual.border_styles();
    let colors = visual.border_colors();

    paint_border_sides(border_box, border, styles, colors, text_color, builder)
}

fn paint_outline(
    laid_out: &LayoutBox,
    styled_node: &StyledNode,
    root_font_size: RootFontSize,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let outline = styled_node.style().outline();
    if !outline.style().is_drawn() {
        return Ok(());
    }

    let outline_color = outline.color().to_graphics();
    if outline_color.is_transparent() {
        return Ok(());
    }

    let border_box = laid_out.border_box();
    if border_box.is_empty() {
        return Ok(());
    }

    let inherited = FontContext::new(ElementFontSize::INITIAL, root_font_size);
    let font_size = styled_node.style().computed_font_size(inherited);
    let fonts = FontContext::new(ElementFontSize::new(font_size), root_font_size);
    let container_width = laid_out.content().size().width();

    let Some(stroke_width) = outline.width().resolve_to_au(fonts, container_width) else {
        return Ok(());
    };
    if stroke_width.is_zero() || stroke_width.is_negative() {
        return Ok(());
    }

    let Some(outline_offset) = outline.offset().resolve_to_au(fonts, container_width) else {
        return Ok(());
    };

    let offset_plus_width = outline_offset.saturating_add(stroke_width);
    let double_expansion = offset_plus_width.saturating_add(offset_plus_width);

    let outer_width = border_box.size().width().saturating_add(double_expansion);
    let outer_height = border_box.size().height().saturating_add(double_expansion);
    let Some(outer_size) = Size::new(outer_width, outer_height) else {
        return Ok(());
    };

    let outer_origin = Point::new(
        border_box.min_x().saturating_sub(offset_plus_width),
        border_box.min_y().saturating_sub(offset_plus_width),
    );
    let outer_box = Rect::new(outer_origin, outer_size);

    paint_outline_sides(outer_box, stroke_width, outline_color, builder)
}

fn paint_outline_sides(
    outer_box: Rect,
    stroke_width: Au,
    outline_color: Color,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let min_x = outer_box.min_x();
    let min_y = outer_box.min_y();
    let box_width = outer_box.size().width();
    let box_height = outer_box.size().height();
    let max_x = outer_box.max_x();
    let max_y = outer_box.max_y();

    let top_origin = Point::new(min_x, min_y);
    paint_horizontal_border(
        builder,
        top_origin,
        box_width,
        stroke_width,
        BorderStyle::Solid,
        outline_color,
    )?;

    let bottom_origin = Point::new(min_x, max_y.saturating_sub(stroke_width));
    paint_horizontal_border(
        builder,
        bottom_origin,
        box_width,
        stroke_width,
        BorderStyle::Solid,
        outline_color,
    )?;

    let vert_h = box_height
        .saturating_sub(stroke_width)
        .saturating_sub(stroke_width);
    let left_origin = Point::new(min_x, min_y.saturating_add(stroke_width));
    paint_vertical_border(
        builder,
        left_origin,
        stroke_width,
        vert_h,
        BorderStyle::Solid,
        outline_color,
    )?;

    let right_origin = Point::new(
        max_x.saturating_sub(stroke_width),
        min_y.saturating_add(stroke_width),
    );
    paint_vertical_border(
        builder,
        right_origin,
        stroke_width,
        vert_h,
        BorderStyle::Solid,
        outline_color,
    )
}

fn paint_border_sides(
    border_box: Rect,
    border: EdgeSizes,
    styles: BorderStyleEdges,
    colors: BorderColorEdges,
    text_color: CssColor,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let min_x = border_box.min_x();
    let min_y = border_box.min_y();
    let box_width = border_box.size().width();
    let box_height = border_box.size().height();
    let max_x = border_box.max_x();
    let max_y = border_box.max_y();

    let top_w = border.top();
    let right_w = border.right();
    let bottom_w = border.bottom();
    let left_w = border.left();

    // Top border
    let top_origin = Point::new(min_x, min_y);
    let top_color = colors.top().resolve(text_color).to_graphics();
    paint_horizontal_border(
        builder,
        top_origin,
        box_width,
        top_w,
        styles.top(),
        top_color,
    )?;

    // Bottom border
    let bottom_origin = Point::new(min_x, max_y.saturating_sub(bottom_w));
    let bottom_color = colors.bottom().resolve(text_color).to_graphics();
    paint_horizontal_border(
        builder,
        bottom_origin,
        box_width,
        bottom_w,
        styles.bottom(),
        bottom_color,
    )?;

    // Left border (between top and bottom to avoid corner overdraw)
    let vert_h = box_height.saturating_sub(top_w).saturating_sub(bottom_w);
    let left_origin = Point::new(min_x, min_y.saturating_add(top_w));
    let left_color = colors.left().resolve(text_color).to_graphics();
    paint_vertical_border(
        builder,
        left_origin,
        left_w,
        vert_h,
        styles.left(),
        left_color,
    )?;

    // Right border (between top and bottom to avoid corner overdraw)
    let right_origin = Point::new(max_x.saturating_sub(right_w), min_y.saturating_add(top_w));
    let right_color = colors.right().resolve(text_color).to_graphics();
    paint_vertical_border(
        builder,
        right_origin,
        right_w,
        vert_h,
        styles.right(),
        right_color,
    )?;

    Ok(())
}

fn paint_horizontal_border(
    builder: &mut DisplayListBuilder,
    origin: Point,
    width: Au,
    thickness: Au,
    style: BorderStyle,
    color: Color,
) -> Result<(), GraphicsError> {
    if thickness.is_zero() || width.is_zero() || style.is_none_or_hidden() || color.is_transparent()
    {
        return Ok(());
    }
    let Some(size) = Size::new(width, thickness) else {
        return Ok(());
    };
    builder.draw_rect(rect_to_px_rect(Rect::new(origin, size)), color)
}

fn paint_vertical_border(
    builder: &mut DisplayListBuilder,
    origin: Point,
    thickness: Au,
    height: Au,
    style: BorderStyle,
    color: Color,
) -> Result<(), GraphicsError> {
    if thickness.is_zero()
        || height.is_zero()
        || style.is_none_or_hidden()
        || color.is_transparent()
    {
        return Ok(());
    }
    let Some(size) = Size::new(thickness, height) else {
        return Ok(());
    };
    builder.draw_rect(rect_to_px_rect(Rect::new(origin, size)), color)
}

/// Draws a replaced box's decoded image — exactly when layout sized the box
/// from it (`IntrinsicSize::Natural`), so layout and paint never disagree on
/// whether an image is there (issue #83). A `Pending` or `Resolved` box has no
/// decoded image to draw.
///
/// The whole image (its natural rectangle, in image pixels) is scaled into
/// the content box (page coordinates): the two coincide only for an unscaled
/// image at the page origin.
fn paint_image(
    laid_out: &LayoutBox,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let IntrinsicSize::Natural(natural) = laid_out.intrinsic_size() else {
        return Ok(());
    };
    let content = laid_out.content();
    if content.is_empty() {
        return Ok(());
    }
    let image_id = image_id_of(laid_out.node());
    builder.draw_image(image_id, natural_rect(natural), rect_to_px_rect(content))
}

/// The image's own pixels, `0, 0` to its natural size: `draw_image`'s source
/// is in image coordinates.
fn natural_rect(natural: NaturalSize) -> PxRect {
    PxRect::new(
        Px::new(0.0),
        Px::new(0.0),
        natural.width().to_px(),
        natural.height().to_px(),
    )
}

/// Draws the glyphs layout placed on this fragment's line (#134, ADR-0031) —
/// each run moved to the fragment's content origin, in the face it names —
/// between the decoration lines of the boxes around it (CSS Text Decoration L3
/// §5.1): underlines, overlines, glyphs, line-throughs.
fn paint_text<'tree, F: FontProvider + ?Sized>(
    laid_out: &LayoutBox,
    styled_node: &'tree StyledNode,
    decorations: &mut DecoratingBoxes<'tree, F>,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let Some(text) = laid_out.text() else {
        return Ok(());
    };
    let boxes = decorations.around(styled_node)?;
    let content = laid_out.content();
    let line = LineSpan::new(&content, content.min_y().saturating_add(text.baseline()));

    decorations.draw(&boxes, DecorationKind::Underline, line, builder)?;
    decorations.draw(&boxes, DecorationKind::Overline, line, builder)?;
    let color = styled_node.style().color().to_graphics();
    if !color.is_transparent() {
        for run in text.runs() {
            let glyphs = run.glyphs().translated(content.min_x(), content.min_y());
            builder.draw_text(glyphs, color, run.font(), run.size())?;
        }
    }
    decorations.draw(&boxes, DecorationKind::LineThrough, line, builder)
}

fn rect_to_px_rect(rect: Rect) -> PxRect {
    PxRect::new(
        rect.min_x().to_px(),
        rect.min_y().to_px(),
        rect.size().width().to_px(),
        rect.size().height().to_px(),
    )
}
