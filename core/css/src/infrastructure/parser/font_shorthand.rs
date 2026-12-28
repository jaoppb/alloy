//! The `font` shorthand and the `font-size` value it shares with the longhand
//! (CSS Fonts 4 §2.5, §2.7).

use crate::domain::computed::font::FontFamilyList;
use crate::domain::computed::text_advance::{FontStyle, FontWeight, LineHeight};
use crate::domain::length::Length;
use crate::domain::system_font::SystemFont;
use crate::infrastructure::cascade::text_values::{
    parse_font_style, parse_font_weight_with_parent, parse_line_height,
};
use crate::infrastructure::parser::token::Token;
use crate::infrastructure::parser::values::{
    length_from_token, parse_font_family, parse_length, split_top_level_commas,
};

/// How many of style, variant, weight and width may precede the size.
const PREFIX_COMPONENTS: usize = 4;

/// What a `font` value says.
pub enum FontShorthand {
    /// One of the system font keywords.
    System(SystemFont),
    /// The longhands written out.
    Explicit(ExplicitFont),
}

/// The five longhands of a written-out `font`, omitted ones already initial.
pub struct ExplicitFont {
    pub style: FontStyle,
    pub weight: FontWeight,
    pub size: Length,
    pub line_height: LineHeight,
    pub family: FontFamilyList,
}

/// `[<style> || <variant> || <weight> || <width>]? <size> [/ <line-height>]?
/// <family>#`, or a system font keyword. `parent_weight` is what `bolder` and
/// `lighter` are relative to.
///
/// `small-caps` and the width keywords are read and have no effect: there is
/// no `font-variant` or `font-stretch` here (issue #534).
#[must_use]
pub fn parse_font(tokens: &[Token], parent_weight: FontWeight) -> Option<FontShorthand> {
    system_font(tokens)
        .map(FontShorthand::System)
        .or_else(|| explicit_font(tokens, parent_weight).map(FontShorthand::Explicit))
}

/// `font-size`: an absolute size keyword or one length. `smaller` and `larger`
/// are outside the cut.
#[must_use]
pub fn parse_font_size(tokens: &[Token]) -> Option<Length> {
    match tokens {
        [Token::Ident(name)] => absolute_size(name),
        _ => parse_length(tokens),
    }
}

/// The `<absolute-size>` keywords, at the sizes browsers give them when
/// `medium` is `16px`.
fn absolute_size(keyword: &str) -> Option<Length> {
    let pixels = match keyword.to_ascii_lowercase().as_str() {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "xxx-large" => 48.0,
        _ => return None,
    };
    Some(Length::Pixels(pixels))
}

fn system_font(tokens: &[Token]) -> Option<SystemFont> {
    let [Token::Ident(name)] = tokens else {
        return None;
    };
    SystemFont::from_keyword(name)
}

fn explicit_font(tokens: &[Token], parent_weight: FontWeight) -> Option<ExplicitFont> {
    let (prefix, rest) = Prefix::read(tokens, parent_weight)?;
    let (size, rest) = rest.split_first()?;
    let size = shorthand_size(size)?;
    let (line_height, rest) = line_height_after_slash(rest)?;
    Some(ExplicitFont {
        style: prefix.style.unwrap_or(FontStyle::Normal),
        weight: prefix.weight.unwrap_or(FontWeight::NORMAL),
        size,
        line_height,
        family: families(rest)?,
    })
}

/// A size in the shorthand, which is never negative.
fn shorthand_size(token: &Token) -> Option<Length> {
    if let Token::Ident(name) = token {
        return absolute_size(name);
    }
    length_from_token(token).filter(|length| length.magnitude() >= 0.0)
}

/// The `/ <line-height>` after the size, `normal` when there is none.
fn line_height_after_slash(tokens: &[Token]) -> Option<(LineHeight, &[Token])> {
    let [Token::Delimiter('/'), rest @ ..] = tokens else {
        return Some((LineHeight::Normal, tokens));
    };
    let (value, rest) = rest.split_first()?;
    let line_height = parse_line_height(core::slice::from_ref(value))?;
    Some((line_height, rest))
}

/// The family list that ends the shorthand. A CSS-wide keyword is not a family
/// name (CSS Fonts 4 §2.1).
fn families(tokens: &[Token]) -> Option<FontFamilyList> {
    if split_top_level_commas(tokens)
        .into_iter()
        .any(is_reserved_name)
    {
        return None;
    }
    parse_font_family(tokens)
}

fn is_reserved_name(entry: &[Token]) -> bool {
    let [Token::Ident(name)] = entry else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "inherit" | "initial" | "unset" | "revert" | "revert-layer" | "default"
    )
}

/// The components before the size. Each may be written once, and `normal`
/// stands for any of them.
#[derive(Default)]
struct Prefix {
    style: Option<FontStyle>,
    weight: Option<FontWeight>,
    variant: Option<SmallCaps>,
    width: Option<Width>,
}

/// `small-caps`, read and not applied.
struct SmallCaps;

/// A width keyword, read and not applied.
struct Width;

impl Prefix {
    /// The leading components of `tokens` and what follows them, or `None`
    /// when there are too many.
    fn read(mut tokens: &[Token], parent_weight: FontWeight) -> Option<(Self, &[Token])> {
        let mut prefix = Self::default();
        let mut taken = 0;
        while let Some((token, rest)) = tokens.split_first() {
            if prefix.absorb(token, parent_weight).is_none() {
                break;
            }
            taken = usize::saturating_add(taken, 1);
            tokens = rest;
        }
        (taken <= PREFIX_COMPONENTS).then_some((prefix, tokens))
    }

    /// Takes `token` into its slot, or `None` when it fits no free one.
    fn absorb(&mut self, token: &Token, parent_weight: FontWeight) -> Option<()> {
        let component = core::slice::from_ref(token);
        if is_keyword(token, "normal") {
            return Some(());
        }
        if let Some(style) = parse_font_style(component) {
            return fill(&mut self.style, style);
        }
        if let Some(weight) = parse_font_weight_with_parent(component, parent_weight) {
            return fill(&mut self.weight, weight);
        }
        if is_keyword(token, "small-caps") {
            return fill(&mut self.variant, SmallCaps);
        }
        if is_width(token) {
            return fill(&mut self.width, Width);
        }
        None
    }
}

fn fill<T>(slot: &mut Option<T>, value: T) -> Option<()> {
    if slot.is_some() {
        return None;
    }
    *slot = Some(value);
    Some(())
}

fn is_keyword(token: &Token, keyword: &str) -> bool {
    matches!(token, Token::Ident(name) if name.eq_ignore_ascii_case(keyword))
}

/// The `<font-width-css3>` keywords other than `normal`.
fn is_width(token: &Token) -> bool {
    [
        "ultra-condensed",
        "extra-condensed",
        "condensed",
        "semi-condensed",
        "semi-expanded",
        "expanded",
        "extra-expanded",
        "ultra-expanded",
    ]
    .iter()
    .any(|keyword| is_keyword(token, keyword))
}
