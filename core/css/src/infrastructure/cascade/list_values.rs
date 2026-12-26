//! List half of the cascade: `list-style`, `list-style-type` and
//! `list-style-position` (CSS Lists L3 §3). `list-style-image` is a recorded
//! cut, so the only image a shorthand may name is `none`.

use std::sync::Arc;

use crate::domain::computed::list_style::{ListStyle, ListStylePosition, ListStyleType};
use crate::domain::computed::style::ComputedStyle;
use crate::infrastructure::parser::token::Token;

pub fn apply(style: &ComputedStyle, property: &str, tokens: &[Token]) -> Option<ComputedStyle> {
    let current = style.list_style().clone();
    let updated = match property {
        "list-style" => parse_shorthand(tokens)?,
        "list-style-type" => current.with_kind(parse_type(single(tokens)?)?),
        "list-style-position" => current.with_position(parse_position(single(tokens)?)?),
        _ => return None,
    };
    Some(style.clone().with_list_style(updated))
}

pub fn reset(style: &ComputedStyle, property: &str) -> Option<ComputedStyle> {
    copy_from(style, ListStyle::initial(), property)
}

pub fn inherit(
    style: &ComputedStyle,
    parent: &ComputedStyle,
    property: &str,
) -> Option<ComputedStyle> {
    copy_from(style, parent.list_style().clone(), property)
}

fn copy_from(style: &ComputedStyle, source: ListStyle, property: &str) -> Option<ComputedStyle> {
    let current = style.list_style().clone();
    let updated = match property {
        "list-style" => source,
        "list-style-type" => current.with_kind(source.kind().clone()),
        "list-style-position" => current.with_position(source.position()),
        _ => return None,
    };
    Some(style.clone().with_list_style(updated))
}

fn single(tokens: &[Token]) -> Option<&Token> {
    let [token] = tokens else {
        return None;
    };
    Some(token)
}

fn parse_type(token: &Token) -> Option<ListStyleType> {
    match token {
        Token::Ident(name) => ListStyleType::from_identifier(name),
        Token::QuotedString(text) => Some(ListStyleType::Text(Arc::from(text.as_str()))),
        _ => None,
    }
}

fn parse_position(token: &Token) -> Option<ListStylePosition> {
    let Token::Ident(name) = token else {
        return None;
    };
    match name.to_ascii_lowercase().as_str() {
        "inside" => Some(ListStylePosition::Inside),
        "outside" => Some(ListStylePosition::Outside),
        _ => None,
    }
}

/// The components of a `list-style` shorthand met so far.
#[derive(Default)]
struct Shorthand {
    kind: Option<ListStyleType>,
    position: Option<ListStylePosition>,
    nones: usize,
}

impl Shorthand {
    fn take(&mut self, token: &Token) -> Option<()> {
        if matches!(token, Token::Ident(name) if name.eq_ignore_ascii_case("none")) {
            self.nones = self.nones.saturating_add(1);
            return Some(());
        }
        if let Some(position) = parse_position(token) {
            return self.position.replace(position).is_none().then_some(());
        }
        let kind = parse_type(token)?;
        self.kind.replace(kind).is_none().then_some(())
    }

    /// A `none` fills whichever of the type and the image was left unnamed
    /// (CSS Lists L3 §3.4); what the value omits is reset.
    fn finish(self) -> Option<ListStyle> {
        let free = if self.kind.is_some() { 1 } else { 2 };
        if self.nones > free {
            return None;
        }
        let unnamed = if self.nones > 0 {
            ListStyleType::None
        } else {
            ListStyleType::Disc
        };
        Some(ListStyle::new(
            self.kind.unwrap_or(unnamed),
            self.position.unwrap_or_default(),
        ))
    }
}

fn parse_shorthand(tokens: &[Token]) -> Option<ListStyle> {
    if tokens.is_empty() {
        return None;
    }
    let mut shorthand = Shorthand::default();
    for token in tokens {
        shorthand.take(token)?;
    }
    shorthand.finish()
}
