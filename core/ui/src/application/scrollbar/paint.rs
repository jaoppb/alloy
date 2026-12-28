//! Each strip is painted on its own surface, from its top left, so that a
//! change to a bar rasters nothing else.

use graphics::{Au, Color, DisplayListBuilder, GraphicsError, PxRect};
use region::ScrollAxis;

use crate::domain::scrollbar::{
    AxisBar, BarHighlight, BarSpot, ScrollbarPart, ScrollbarTheme, Scrollbars, Span,
};

/// The rows of an arrow's triangle, one pixel each.
const ARROW_ROWS: i32 = 4;

/// Which way an arrow points along its bar.
#[derive(Clone, Copy)]
enum Pointing {
    Back,
    Forward,
}

/// One strip being painted, in coordinates along and across it.
struct Strip<'a> {
    axis: ScrollAxis,
    bar: AxisBar,
    theme: &'a ScrollbarTheme,
    highlight: BarHighlight,
}

/// Paints the strip of `axis`, or nothing when it has none.
///
/// # Errors
///
/// [`GraphicsError`] when the builder refuses a rectangle.
pub fn paint_scrollbar_strip(
    bars: &Scrollbars,
    axis: ScrollAxis,
    highlight: BarHighlight,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let Some(bar) = bars.bar(axis) else {
        return Ok(());
    };
    let strip = Strip {
        axis,
        bar,
        theme: bars.theme(),
        highlight,
    };
    strip.paint(builder)
}

/// Paints the corner square on a surface of its own.
///
/// # Errors
///
/// [`GraphicsError`] when the builder refuses the rectangle.
pub fn paint_scrollbar_corner(
    theme: &ScrollbarTheme,
    builder: &mut DisplayListBuilder,
) -> Result<(), GraphicsError> {
    let side = theme.thickness().to_px();
    let square = PxRect::new(Au::ZERO.to_px(), Au::ZERO.to_px(), side, side);
    builder.draw_rect(square, theme.track())
}

impl Strip<'_> {
    fn paint(&self, builder: &mut DisplayListBuilder) -> Result<(), GraphicsError> {
        let whole = self.bar.forward_arrow().end();
        let background = self.area(Au::ZERO, whole, Au::ZERO, self.theme.thickness());
        builder.draw_rect(background, self.theme.track())?;
        self.paint_arrow(self.bar.back_arrow(), Pointing::Back, builder)?;
        self.paint_arrow(self.bar.forward_arrow(), Pointing::Forward, builder)?;
        self.bar
            .handle()
            .map_or(Ok(()), |handle| self.paint_handle(handle, builder))
    }

    fn paint_handle(
        &self,
        handle: Span,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let inset = self.theme.handle_inset();
        let across = self
            .theme
            .thickness()
            .saturating_sub(inset.saturating_add(inset));
        let colour = self.shade(
            ScrollbarPart::Handle,
            [
                self.theme.handle(),
                self.theme.handle_hovered(),
                self.theme.handle_pressed(),
            ],
        );
        let area = self.area(handle.start(), handle.length(), inset, across);
        builder.draw_rounded_rect(area, colour, self.theme.handle_radius().to_px())
    }

    fn paint_arrow(
        &self,
        button: Span,
        pointing: Pointing,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let part = match pointing {
            Pointing::Back => ScrollbarPart::BackArrow,
            Pointing::Forward => ScrollbarPart::ForwardArrow,
        };
        let background = self.shade(
            part,
            [
                self.theme.track(),
                self.theme.button_hovered(),
                self.theme.button_pressed(),
            ],
        );
        let thickness = self.theme.thickness();
        let area = self.area(button.start(), button.length(), Au::ZERO, thickness);
        builder.draw_rect(area, background)?;
        self.paint_triangle(button, pointing, builder)
    }

    fn paint_triangle(
        &self,
        button: Span,
        pointing: Pointing,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let colour = if self.bar.scrolls() {
            self.theme.arrow()
        } else {
            self.theme.arrow_disabled()
        };
        let middle = half(self.theme.thickness());
        let top = button
            .start()
            .saturating_add(half(button.length().saturating_sub(pixels(ARROW_ROWS))));
        (0..ARROW_ROWS).try_for_each(|row| {
            let wide = match pointing {
                Pointing::Back => row,
                Pointing::Forward => ARROW_ROWS.saturating_sub(row).saturating_sub(1),
            };
            let across = pixels(wide.saturating_mul(2).saturating_add(1));
            let from = middle.saturating_sub(half(across));
            let area = self.area(top.saturating_add(pixels(row)), pixels(1), from, across);
            builder.draw_rect(area, colour)
        })
    }

    /// The colour of `part` among its resting, hovered and pressed ones.
    fn shade(&self, part: ScrollbarPart, [resting, hovered, pressed]: [Color; 3]) -> Color {
        let spot = Some(BarSpot {
            axis: self.axis,
            part,
        });
        if self.highlight.pressed() == spot {
            return pressed;
        }
        if self.highlight.pressed().is_none() && self.highlight.hovered() == spot {
            return hovered;
        }
        resting
    }

    fn area(&self, along: Au, length: Au, across: Au, width: Au) -> PxRect {
        let [along, length, across, width] = [along, length, across, width].map(Au::to_px);
        match self.axis {
            ScrollAxis::Vertical => PxRect::new(across, along, width, length),
            ScrollAxis::Horizontal => PxRect::new(along, across, length, width),
        }
    }
}

const fn pixels(count: i32) -> Au {
    Au::from_raw(count.saturating_mul(graphics::AU_PER_PX))
}

/// Half of `length`, in whole pixels, so that edges stay sharp.
const fn half(length: Au) -> Au {
    pixels(length.raw() / graphics::AU_PER_PX / 2)
}
