//! The `font` shorthand in the cascade: the five longhands it sets, applied
//! and copied for `initial`, `inherit` and `unset`.

use crate::application::ports::SystemFonts;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::computed::text_advance::{FontWeight, LineHeight};
use crate::domain::length::Length;
use crate::domain::system_font::SystemFontStyle;
use crate::infrastructure::parser::font_shorthand::{ExplicitFont, FontShorthand, parse_font};
use crate::infrastructure::parser::token::Token;

/// `style` with `font` set from `tokens`, or `None` when the value is invalid.
pub fn apply(
    style: &ComputedStyle,
    parent_weight: FontWeight,
    system_fonts: &dyn SystemFonts,
    tokens: &[Token],
) -> Option<ComputedStyle> {
    let font = match parse_font(tokens, parent_weight)? {
        FontShorthand::System(keyword) => written_out(&system_fonts.system_font(keyword)),
        FontShorthand::Explicit(font) => font,
    };
    Some(with_font(style, font))
}

/// `style` with every longhand of `font` taken from `source`.
pub fn copy(style: &ComputedStyle, source: &ComputedStyle) -> ComputedStyle {
    let text = source.text_advance();
    with_font(
        style,
        ExplicitFont {
            style: text.font_style(),
            weight: text.font_weight(),
            size: source.font_size(),
            line_height: text.line_height(),
            family: source.font_family().clone(),
        },
    )
}

fn written_out(system: &SystemFontStyle) -> ExplicitFont {
    ExplicitFont {
        style: system.style(),
        weight: system.weight(),
        size: Length::Pixels(system.size().to_px().get()),
        line_height: LineHeight::Normal,
        family: system.family().clone(),
    }
}

fn with_font(style: &ComputedStyle, font: ExplicitFont) -> ComputedStyle {
    let text = style
        .text_advance()
        .with_font_style(font.style)
        .with_font_weight(font.weight)
        .with_line_height(font.line_height);
    style
        .clone()
        .with_font_size(font.size)
        .with_font_family(font.family)
        .with_text_advance(text)
}
