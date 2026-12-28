//! Component-value parsing: the tokens of a declaration's value turned into the
//! computed-value vocabulary the cascade applies.
//!
//! The v0.5 B1 slice was deliberately narrow — the lengths `px` / `em` /
//! `rem` / `%` / `pt`, the colour forms `#rgb` / `#rrggbb` plus a handful of
//! names, and the `display` keywords `ComputedStyle` already carries. B2
//! (`plano:435-443`) adds the functional colour notation `rgb()` / `rgba()`
//! (CSS Color L4 §5.1, legacy comma syntax); the full CSS colour name table
//! remains out of the cut. A value outside this set makes the declaration
//! drop with a note, never a silently wrong colour.

use crate::domain::computed::line_width::LineWidth;
use graphics::Opacity;

use crate::domain::color::CssColor;
use crate::domain::computed::display::Display;
use crate::domain::computed::edges::{LengthEdges, MarginEdges};
use crate::domain::computed::flex::{
    AlignContent, AlignItems, AlignSelf, FlexDirection, FlexFactor, FlexWrap, JustifyContent,
};
use crate::domain::computed::font::{FamilyName, FontFamily, FontFamilyList, GenericFamily};
use crate::domain::computed::inline_style::{TextAlign, WhiteSpace};
use crate::domain::computed::outline::{Outline, OutlineStyle};
use crate::domain::computed::overflow::Overflow;
use crate::domain::computed::position::{PositionType, ZIndex};
use crate::domain::computed::sizing::{BoxSizing, Sizing};
use crate::domain::computed::text_advance::{
    FontStyle, FontWeight, LineHeight, LineHeightFactor, LineHeightPercentage,
};
use crate::domain::computed::visibility::Visibility;
use crate::domain::declaration::DeclarationValue;
use crate::domain::length::Length;
use crate::infrastructure::parser::token::{NumericType, Token};
use crate::infrastructure::parser::tokenizer::tokenize;

/// A percentage's divisor, turning `50%` into the unit fraction `0.5`.
const PERCENT_DIVISOR: f32 = 100.0;

/// The non-whitespace tokens of a declaration's value.
#[must_use]
pub(crate) fn value_tokens(value: &DeclarationValue) -> Vec<Token> {
    significant_tokens(value.as_str())
}

/// The non-whitespace tokens of raw value text — the one tokenizer path every
/// value parser shares, so a value tokenized in a test reads exactly as the
/// cascade sees it.
#[must_use]
pub(crate) fn significant_tokens(source: &str) -> Vec<Token> {
    tokenize(source)
        .iter()
        .map(|spanned| spanned.token().clone())
        .filter(|token| !token.is_whitespace())
        .collect()
}

/// One length component: a dimension in a supported unit, a percentage, or the
/// unitless `0`.
#[must_use]
pub(crate) fn length_from_token(token: &Token) -> Option<Length> {
    match token {
        Token::Dimension(magnitude, _, unit) => length_with_unit(*magnitude, unit),
        Token::Percentage(magnitude) => Some(Length::Percent(*magnitude)),
        Token::Number(magnitude, _) if *magnitude == 0.0 => Some(Length::ZERO),
        _ => None,
    }
}

fn length_with_unit(magnitude: f32, unit: &str) -> Option<Length> {
    match unit.to_ascii_lowercase().as_str() {
        "px" => Some(Length::Pixels(magnitude)),
        "em" => Some(Length::Em(magnitude)),
        "rem" => Some(Length::Rem(magnitude)),
        "pt" => Some(Length::Points(magnitude)),
        _ => None,
    }
}

/// A single-component length value — `font-size: 1.2em`.
#[must_use]
pub(crate) fn parse_length(tokens: &[Token]) -> Option<Length> {
    match tokens {
        [only] => length_from_token(only),
        _ => None,
    }
}

/// One `<line-width>` component: a non-negative length, or `thin` / `medium` /
/// `thick` (CSS Backgrounds 3 §3.3; a percentage is not one).
#[must_use]
pub(crate) fn line_width_from_token(token: &Token) -> Option<Length> {
    match token {
        Token::Ident(name) => LineWidth::from_keyword(name).map(LineWidth::length),
        _ => length_from_token(token)
            .filter(|length| !length.is_percentage() && length.magnitude() >= 0.0),
    }
}

/// A single-component `<line-width>` — `border-top-width: thick`.
#[must_use]
pub(crate) fn parse_line_width(tokens: &[Token]) -> Option<Length> {
    match tokens {
        [only] => line_width_from_token(only),
        _ => None,
    }
}

/// `border-width`: one to four `<line-width>` components.
#[must_use]
pub(crate) fn parse_line_width_edges(tokens: &[Token]) -> Option<LengthEdges> {
    let widths: Option<Vec<Length>> = tokens.iter().map(line_width_from_token).collect();
    expand_edges(&widths?)
}

/// The one-to-four component shorthand of `margin` and `padding`
/// (CSS Box Model §8.3).
#[must_use]
pub(crate) fn parse_length_edges(tokens: &[Token]) -> Option<LengthEdges> {
    let lengths: Option<Vec<Length>> = tokens.iter().map(length_from_token).collect();
    expand_edges(&lengths?)
}

/// The `margin` shorthand: as [`parse_length_edges`], where any component may
/// also be `auto`.
#[must_use]
pub(crate) fn parse_margin_edges(tokens: &[Token]) -> Option<MarginEdges> {
    let margins: Option<Vec<Sizing>> = tokens
        .iter()
        .map(|token| parse_sizing(core::slice::from_ref(token)))
        .collect();
    expand_edges(&margins?)
}

fn expand_edges<T: Copy>(lengths: &[T]) -> Option<LengthEdges<T>> {
    match lengths {
        [all] => Some(LengthEdges::uniform(*all)),
        [block, inline] => Some(LengthEdges::new(*block, *inline, *block, *inline)),
        [top, inline, bottom] => Some(LengthEdges::new(*top, *inline, *bottom, *inline)),
        [top, right, bottom, left] => Some(LengthEdges::new(*top, *right, *bottom, *left)),
        _ => None,
    }
}

/// A colour: `#rgb`, `#rrggbb`, `transparent`, one of the basic named
/// colours, or `rgb()` / `rgba()`. Anything else is `None`.
#[must_use]
pub(crate) fn parse_color(tokens: &[Token]) -> Option<CssColor> {
    match tokens {
        [Token::Hash(digits)] => CssColor::from_hex_digits(digits),
        [Token::Ident(name)] => CssColor::from_keyword(&name.to_ascii_lowercase()),
        _ => functional_color(tokens),
    }
}

/// `rgb(r, g, b)` / `rgba(r, g, b, a)` — CSS Color L4 §5.1's legacy,
/// comma-separated syntax. The modern space-separated syntax is outside this
/// cut, same as the full colour name table.
fn functional_color(tokens: &[Token]) -> Option<CssColor> {
    let (name, arguments) = function_call(tokens)?;
    match name.to_ascii_lowercase().as_str() {
        "rgb" => rgb_color(arguments),
        "rgba" => rgba_color(arguments),
        _ => None,
    }
}

/// A function token's name and its arguments, stripped of the closing `)` —
/// `value_tokens` already dropped every whitespace token, so the opening `(`
/// is folded into [`Token::Function`] and never appears on its own.
#[must_use]
pub(crate) fn function_call(tokens: &[Token]) -> Option<(&str, &[Token])> {
    let [
        Token::Function(name),
        arguments @ ..,
        Token::CloseParenthesis,
    ] = tokens
    else {
        return None;
    };
    Some((name.as_str(), arguments))
}

/// `rgb(r, g, b)`: three integers, each clamped into `[0, 255]`
/// (CSS Color L4 §5.1) — a malformed component (not a bare number) refuses
/// the whole colour, an out-of-range one clamps rather than refusing.
fn rgb_color(arguments: &[Token]) -> Option<CssColor> {
    let parts = split_top_level_commas(arguments);
    let [red, green, blue] = parts.as_slice() else {
        return None;
    };
    Some(CssColor::rgb(
        channel(red)?,
        channel(green)?,
        channel(blue)?,
    ))
}

/// `rgba(r, g, b, a)`: the same three components as [`rgb_color`], plus an
/// alpha given as `0`–`1` or a percentage.
fn rgba_color(arguments: &[Token]) -> Option<CssColor> {
    let parts = split_top_level_commas(arguments);
    let [red, green, blue, alpha] = parts.as_slice() else {
        return None;
    };
    Some(CssColor::rgba(
        channel(red)?,
        channel(green)?,
        channel(blue)?,
        alpha_channel(alpha)?,
    ))
}

/// `tokens` split at every comma that is not nested inside a function call or
/// a parenthesised block (CSS Values 4 §2.6, the `#` multiplier separates
/// top-level items only). Tokens are flat — `rgba(` is one [`Token::Function`]
/// followed by its arguments and a [`Token::CloseParenthesis`] — so a plain
/// split would cut `0 1px rgba(0, 0, 0, .2)` into four broken pieces.
///
/// Mirrors [`slice::split`]: no comma yields one part, a trailing comma yields
/// a trailing empty part.
#[must_use]
pub(crate) fn split_top_level_commas(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let mut rest = tokens;
    while let Some(comma) = top_level_comma(rest) {
        let (part, tail) = rest.split_at(comma);
        parts.push(part);
        rest = tail.get(1..).unwrap_or_default();
    }
    parts.push(rest);
    parts
}

/// The index of the first comma of `tokens` at parenthesis depth zero.
fn top_level_comma(tokens: &[Token]) -> Option<usize> {
    let mut depth: usize = 0;
    tokens.iter().position(|token| {
        let at_top_level = depth == 0 && matches!(token, Token::Comma);
        depth = paren_depth(depth, token);
        at_top_level
    })
}

/// `tokens` cut into component values (CSS Syntax 3 §5.4.7): a whole function
/// call — through its matching `)` — is one component, every other token is a
/// component of its own. This is how a multi-token `rgba(…)` or `minmax(…)`
/// reads as a single value in a space-separated list.
pub(crate) fn component_values(tokens: &[Token]) -> impl Iterator<Item = &[Token]> {
    let mut rest = tokens;
    core::iter::from_fn(move || {
        let head = rest.first()?;
        let width = component_width(head, rest).clamp(1, rest.len());
        let (component, tail) = rest.split_at(width);
        rest = tail;
        Some(component)
    })
}

/// One `r` / `g` / `b` component: a bare integer, clamped into `[0, 255]`.
///
/// Reuses [`graphics::Opacity`]'s clamp-then-round rather than writing a
/// second float→`u8` narrowing: `core/graphics/src/domain/convert.rs` is this
/// workspace's one sanctioned place for that conversion (`ADR-0016`), and
/// `core/css` has no carve-out of its own to duplicate it. Scaling the
/// `[0, 255]` component onto `Opacity`'s `[0, 1]` unit interval and back is
/// exact for the integers this cut accepts.
fn channel(tokens: &[Token]) -> Option<u8> {
    let [Token::Number(value, _)] = tokens else {
        return None;
    };
    Opacity::from_unit_interval(*value / f32::from(u8::MAX)).map(Opacity::level)
}

/// The alpha component of `rgba()`: `0`–`1` as a bare number, or a percentage.
fn alpha_channel(tokens: &[Token]) -> Option<u8> {
    match tokens {
        [Token::Number(value, _)] => Opacity::from_unit_interval(*value).map(Opacity::level),
        [Token::Percentage(value)] => {
            Opacity::from_unit_interval(*value / PERCENT_DIVISOR).map(Opacity::level)
        }
        _ => None,
    }
}

/// The `background` shorthand (CSS Backgrounds & Borders L3 §3.10), narrowed to
/// the single component this cut resolves: the background **colour**. `url()`
/// layers, `linear-gradient()` and the position / size / repeat / attachment
/// keywords are scanned past; `none` clears the colour to `transparent`.
///
/// `None` when the value names no colour and is not `none`, so a previous
/// `background-color` stands rather than being silently cleared. The image
/// itself is not fetched — a v0.7 line in `tests/data/MANIFEST.md`.
#[must_use]
pub(crate) fn parse_background_shorthand(tokens: &[Token]) -> Option<CssColor> {
    first_color(tokens).or_else(|| names_keyword(tokens, "none").then_some(CssColor::TRANSPARENT))
}

/// Whether `tokens` contains the bare identifier `keyword`, case-insensitively.
fn names_keyword(tokens: &[Token], keyword: &str) -> bool {
    tokens
        .iter()
        .any(|token| matches!(token, Token::Ident(name) if name.eq_ignore_ascii_case(keyword)))
}

/// The first run of `tokens` that reads as a colour — one `#hex` / name token,
/// or a whole `rgb()` / `rgba()` call — scanning past everything else.
fn first_color(tokens: &[Token]) -> Option<CssColor> {
    component_values(tokens).find_map(parse_color)
}

/// How many tokens the component at `head` spans: a function call runs
/// through its matching `)`, anything else is a single token.
fn component_width(head: &Token, tokens: &[Token]) -> usize {
    match head {
        Token::Function(_) => function_span(tokens),
        _ => 1,
    }
}

/// How many tokens the function call opening `tokens` spans, its matching `)`
/// included — or all of them when the call is never closed (CSS Syntax 3
/// §5.4.9: end of input closes an open function).
#[must_use]
pub(crate) fn function_span(tokens: &[Token]) -> usize {
    let mut depth: usize = 0;
    for (index, token) in tokens.iter().enumerate() {
        depth = paren_depth(depth, token);
        if depth == 0 {
            return index.saturating_add(1);
        }
    }
    tokens.len()
}

const fn paren_depth(depth: usize, token: &Token) -> usize {
    match token {
        Token::Function(_) | Token::OpenParenthesis => depth.saturating_add(1),
        Token::CloseParenthesis => depth.saturating_sub(1),
        _ => depth,
    }
}

/// The `display` keywords [`Display`] carries.
#[must_use]
pub(crate) fn parse_display(tokens: &[Token]) -> Option<Display> {
    keyword(tokens).and_then(|name| name.parse().ok())
}

// ---- v0.5 B4: the properties the real layout engine reads -----------------

/// The single, lowercased identifier a keyword-valued property expects.
pub(crate) fn keyword(tokens: &[Token]) -> Option<String> {
    let [Token::Ident(name)] = tokens else {
        return None;
    };
    Some(name.to_ascii_lowercase())
}

/// `width` / `height` / `flex-basis`: `auto` or one length.
#[must_use]
pub(crate) fn parse_sizing(tokens: &[Token]) -> Option<Sizing> {
    if keyword(tokens).is_some_and(|name| name == "auto") {
        return Some(Sizing::Auto);
    }
    parse_length(tokens).map(Sizing::Fixed)
}

/// `box-sizing` (CSS Box Sizing L3 §5).
#[must_use]
pub(crate) fn parse_box_sizing(tokens: &[Token]) -> Option<BoxSizing> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "content-box" => Some(BoxSizing::ContentBox),
        "border-box" => Some(BoxSizing::BorderBox),
        _ => None,
    })
}

/// `text-align` (CSS Text L3 §7.3) — the four physical keywords of the cut.
#[must_use]
pub(crate) fn parse_text_align(tokens: &[Token]) -> Option<TextAlign> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "left" => Some(TextAlign::Left),
        "right" => Some(TextAlign::Right),
        "center" => Some(TextAlign::Center),
        "justify" => Some(TextAlign::Justify),
        _ => None,
    })
}

/// `white-space` (CSS Text L3 §4.1.1) — `pre-wrap` / `pre-line` are out.
#[must_use]
pub(crate) fn parse_white_space(tokens: &[Token]) -> Option<WhiteSpace> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "normal" => Some(WhiteSpace::Normal),
        "pre" => Some(WhiteSpace::Pre),
        "pre-wrap" => Some(WhiteSpace::PreWrap),
        "pre-line" => Some(WhiteSpace::PreLine),
        "nowrap" => Some(WhiteSpace::NoWrap),
        _ => None,
    })
}

/// `visibility` (CSS 2.2 §11.2).
#[must_use]
pub(crate) fn parse_visibility(tokens: &[Token]) -> Option<Visibility> {
    keyword(tokens).and_then(|name| name.parse().ok())
}

/// `outline-style` (CSS UI 4 §3.3).
#[must_use]
pub(crate) fn parse_outline_style(tokens: &[Token]) -> Option<OutlineStyle> {
    keyword(tokens).and_then(|name| name.parse().ok())
}

fn classify_outline_component(
    chunk: &[Token],
    color: &mut Option<CssColor>,
    style: &mut Option<OutlineStyle>,
    width: &mut Option<Length>,
) -> bool {
    if let Some(c) = parse_color(chunk) {
        if color.is_some() {
            return false;
        }
        *color = Some(c);
        return true;
    }
    if let Some(s) = parse_outline_style(chunk) {
        if style.is_some() {
            return false;
        }
        *style = Some(s);
        return true;
    }
    if let Some(w) = parse_line_width(chunk) {
        if width.is_some() {
            return false;
        }
        *width = Some(w);
        return true;
    }
    false
}

/// `outline` shorthand (CSS UI 4 §3).
#[must_use]
pub(crate) fn parse_outline_shorthand(tokens: &[Token]) -> Option<Outline> {
    let mut color = None;
    let mut style = None;
    let mut width = None;
    let mut count: usize = 0;

    for chunk in component_values(tokens) {
        count = count.saturating_add(1);
        if count > 3 || !classify_outline_component(chunk, &mut color, &mut style, &mut width) {
            return None;
        }
    }

    if count == 0 {
        return None;
    }

    let initial = Outline::initial();
    let initial_color = initial.color();
    let initial_style = initial.style();
    let initial_width = initial.width();
    Some(Outline::new(
        color.unwrap_or(initial_color),
        style.unwrap_or(initial_style),
        width.unwrap_or(initial_width),
        initial.offset(),
    ))
}

/// `flex-direction` (CSS Flexbox L1 §5.1).
#[must_use]
pub(crate) fn parse_flex_direction(tokens: &[Token]) -> Option<FlexDirection> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "row" => Some(FlexDirection::Row),
        "row-reverse" => Some(FlexDirection::RowReverse),
        "column" => Some(FlexDirection::Column),
        "column-reverse" => Some(FlexDirection::ColumnReverse),
        _ => None,
    })
}

/// `flex-wrap` (CSS Flexbox L1 §5.2).
#[must_use]
pub(crate) fn parse_flex_wrap(tokens: &[Token]) -> Option<FlexWrap> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "nowrap" => Some(FlexWrap::NoWrap),
        "wrap" => Some(FlexWrap::Wrap),
        "wrap-reverse" => Some(FlexWrap::WrapReverse),
        _ => None,
    })
}

/// `justify-content` (CSS Flexbox L1 §8.2).
#[must_use]
pub(crate) fn parse_justify_content(tokens: &[Token]) -> Option<JustifyContent> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "flex-start" => Some(JustifyContent::FlexStart),
        "flex-end" => Some(JustifyContent::FlexEnd),
        "center" => Some(JustifyContent::Center),
        "space-between" => Some(JustifyContent::SpaceBetween),
        "space-around" => Some(JustifyContent::SpaceAround),
        "space-evenly" => Some(JustifyContent::SpaceEvenly),
        _ => None,
    })
}

/// `align-items` (CSS Flexbox L1 §8.3).
#[must_use]
pub(crate) fn parse_align_items(tokens: &[Token]) -> Option<AlignItems> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "flex-start" => Some(AlignItems::FlexStart),
        "flex-end" => Some(AlignItems::FlexEnd),
        "center" => Some(AlignItems::Center),
        "stretch" => Some(AlignItems::Stretch),
        "baseline" => Some(AlignItems::Baseline),
        _ => None,
    })
}

/// `align-content` (CSS Flexbox L1 §8.4).
#[must_use]
pub(crate) fn parse_align_content(tokens: &[Token]) -> Option<AlignContent> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "flex-start" => Some(AlignContent::FlexStart),
        "flex-end" => Some(AlignContent::FlexEnd),
        "center" => Some(AlignContent::Center),
        "space-between" => Some(AlignContent::SpaceBetween),
        "space-around" => Some(AlignContent::SpaceAround),
        "stretch" => Some(AlignContent::Stretch),
        _ => None,
    })
}

/// `align-self` (CSS Flexbox L1 §8.3).
#[must_use]
pub(crate) fn parse_align_self(tokens: &[Token]) -> Option<AlignSelf> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "auto" => Some(AlignSelf::Auto),
        "flex-start" => Some(AlignSelf::FlexStart),
        "flex-end" => Some(AlignSelf::FlexEnd),
        "center" => Some(AlignSelf::Center),
        "stretch" => Some(AlignSelf::Stretch),
        "baseline" => Some(AlignSelf::Baseline),
        _ => None,
    })
}

/// `flex-grow` / `flex-shrink`: one non-negative number.
#[must_use]
pub(crate) fn parse_flex_factor(tokens: &[Token]) -> Option<FlexFactor> {
    let [Token::Number(value, _)] = tokens else {
        return None;
    };
    FlexFactor::new(*value)
}

/// `font-family` (CSS Fonts L4 §5.1): a comma-separated list where each entry is
/// a quoted string, one or more bare identifiers folded to a single-space name,
/// or a bare generic keyword (`serif` / `sans-serif` / `monospace`). A name
/// [`FamilyName`] refuses is skipped and a long chain is cut by
/// [`FontFamilyList`] — a documented cut, not a refusal.
#[must_use]
pub(crate) fn parse_font_family(tokens: &[Token]) -> Option<FontFamilyList> {
    if tokens.is_empty() {
        return None;
    }
    let parts = split_top_level_commas(tokens);
    let families: Option<Vec<FamilyEntry>> =
        parts.iter().map(|part| family_from_part(part)).collect();
    Some(FontFamilyList::from_families(
        families?.into_iter().filter_map(FamilyEntry::kept),
    ))
}

/// What one well-formed entry of a `font-family` list comes to.
enum FamilyEntry {
    Kept(FontFamily),
    /// A name too long to keep.
    Skipped,
}

impl FamilyEntry {
    fn kept(self) -> Option<FontFamily> {
        match self {
            Self::Kept(family) => Some(family),
            Self::Skipped => None,
        }
    }
}

/// One comma-separated entry of a `font-family` list, `None` for a syntax
/// error.
fn family_from_part(tokens: &[Token]) -> Option<FamilyEntry> {
    if tokens.is_empty() {
        return None;
    }
    if let [Token::QuotedString(name)] = tokens {
        return Some(named(name));
    }
    named_or_generic(tokens)
}

/// A run of bare identifiers: a generic keyword when the run is exactly one of
/// the three, otherwise the identifiers folded to one space-separated name
/// (CSS Fonts L4 §5.1 — consecutive identifiers collapse to a single space).
fn named_or_generic(tokens: &[Token]) -> Option<FamilyEntry> {
    let names: Option<Vec<&str>> = tokens.iter().map(identifier_text).collect();
    let joined = names?.join(" ");
    if let Some(generic) = generic_family(&joined) {
        return Some(FamilyEntry::Kept(FontFamily::Generic(generic)));
    }
    Some(named(&joined))
}

fn named(name: &str) -> FamilyEntry {
    FamilyName::new(name).map_or(FamilyEntry::Skipped, |name| {
        FamilyEntry::Kept(FontFamily::Named(name))
    })
}

const fn identifier_text(token: &Token) -> Option<&str> {
    match token {
        Token::Ident(name) => Some(name.as_str()),
        _ => None,
    }
}

fn generic_family(name: &str) -> Option<GenericFamily> {
    match name.to_ascii_lowercase().as_str() {
        "serif" => Some(GenericFamily::Serif),
        "sans-serif" => Some(GenericFamily::SansSerif),
        "monospace" => Some(GenericFamily::Monospace),
        _ => None,
    }
}

/// `position` (CSS Positioned Layout L3 §2).
#[must_use]
pub(crate) fn parse_position(tokens: &[Token]) -> Option<PositionType> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "static" => Some(PositionType::Static),
        "relative" => Some(PositionType::Relative),
        "absolute" => Some(PositionType::Absolute),
        "fixed" => Some(PositionType::Fixed),
        "sticky" => Some(PositionType::Sticky),
        _ => None,
    })
}

/// The integer a numeric token stands for, or `None` when it is not one. A
/// value past the `i32` range takes the closest supported one (CSS Values L4
/// §5).
///
/// `as` casts are denied and there is no `TryFrom<f32>` for `i32`, so the value
/// is round-tripped through its decimal text: `2.0` prints as `2`, while `1.5`
/// prints as `1.5` and fails to parse.
pub(crate) fn integer_value(value: f32) -> Option<i32> {
    let wide = format!("{value}").parse::<i128>().ok()?;
    i32::try_from(wide.clamp(i128::from(i32::MIN), i128::from(i32::MAX))).ok()
}

/// `z-index` (CSS Positioned Layout L3 §4).
#[must_use]
pub(crate) fn parse_z_index(tokens: &[Token]) -> Option<ZIndex> {
    if keyword(tokens).is_some_and(|name| name == "auto") {
        return Some(ZIndex::Auto);
    }
    let [Token::Number(value, NumericType::Integer)] = tokens else {
        return None;
    };
    integer_value(*value).map(ZIndex::Index)
}

/// `overflow` (CSS Overflow L3 §3).
#[must_use]
pub(crate) fn parse_overflow(tokens: &[Token]) -> Option<Overflow> {
    keyword(tokens).and_then(|name| match name.as_str() {
        "visible" => Some(Overflow::Visible),
        "hidden" => Some(Overflow::Hidden),
        "clip" => Some(Overflow::Clip),
        "scroll" => Some(Overflow::Scroll),
        "auto" => Some(Overflow::Auto),
        _ => None,
    })
}

/// Constraint sizing (`min-width`, `max-width`, `min-height`, `max-height`):
/// `auto`, `none` or a length.
#[must_use]
pub(crate) fn parse_constraint_sizing(tokens: &[Token]) -> Option<Sizing> {
    if keyword(tokens).is_some_and(|name| name == "auto" || name == "none") {
        return Some(Sizing::Auto);
    }
    // Negative `min-*` / `max-*` values are invalid (CSS Sizing 3 §3).
    parse_length(tokens)
        .filter(|length| length.magnitude() >= 0.0)
        .map(Sizing::Fixed)
}

/// Parses `font-weight` keywords and numeric weights.
#[must_use]
pub fn parse_font_weight(tokens: &[Token]) -> Option<FontWeight> {
    match tokens {
        [Token::Ident(name)] => match name.to_ascii_lowercase().as_str() {
            "normal" => Some(FontWeight::NORMAL),
            "bold" => Some(FontWeight::BOLD),
            _ => None,
        },
        [Token::Number(value, _)] => integer_weight(*value).and_then(FontWeight::new),
        _ => None,
    }
}

fn integer_weight(value: f32) -> Option<u16> {
    format!("{value}").parse::<u16>().ok()
}

/// Parses `font-weight`, resolving `bolder` / `lighter` against `parent_weight`.
///
/// `parent_weight` is the **parent's** computed weight (CSS Fonts 4 §2.2),
/// never the element's own in-progress one, which a lower-precedence rule such
/// as the UA's `h1 { font-weight: bold }` may already have raised.
#[must_use]
pub fn parse_font_weight_with_parent(
    tokens: &[Token],
    parent_weight: FontWeight,
) -> Option<FontWeight> {
    let [Token::Ident(name)] = tokens else {
        return parse_font_weight(tokens);
    };
    match name.to_ascii_lowercase().as_str() {
        "bolder" => Some(parent_weight.bolder()),
        "lighter" => Some(parent_weight.lighter()),
        _ => parse_font_weight(tokens),
    }
}

/// Parses `font-style`: `normal`, `italic`, `oblique`.
#[must_use]
pub fn parse_font_style(tokens: &[Token]) -> Option<FontStyle> {
    match tokens {
        [Token::Ident(name)] => match name.to_ascii_lowercase().as_str() {
            "normal" => Some(FontStyle::Normal),
            "italic" => Some(FontStyle::Italic),
            "oblique" => Some(FontStyle::Oblique),
            _ => None,
        },
        _ => None,
    }
}

/// Parses `line-height`: `normal`, `<length>`, `<number>`, `<percentage>`.
#[must_use]
pub fn parse_line_height(tokens: &[Token]) -> Option<LineHeight> {
    match tokens {
        [Token::Ident(name)] if name.eq_ignore_ascii_case("normal") => Some(LineHeight::Normal),
        [Token::Number(value, _)] if *value >= 0.0 => {
            if *value == 0.0 {
                return Some(LineHeight::Length(Length::ZERO));
            }
            Some(LineHeight::Number(LineHeightFactor::new(*value)))
        }
        [Token::Percentage(value)] if *value >= 0.0 => {
            Some(LineHeight::Percentage(LineHeightPercentage::new(*value)))
        }
        _ => parse_length(tokens)
            .filter(|length| length.magnitude() >= 0.0)
            .map(LineHeight::Length),
    }
}
