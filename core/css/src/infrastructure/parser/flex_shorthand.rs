//! The `flex` and `flex-flow` shorthands and the `order` property (CSS Flexbox
//! L1 §5.3, §5.4, §7.1).

use crate::domain::computed::flex::{FlexDirection, FlexFactor, FlexOrder, FlexWrap};
use crate::domain::computed::sizing::Sizing;
use crate::domain::length::Length;
use crate::infrastructure::parser::token::{NumericType, Token};
use crate::infrastructure::parser::values::{
    integer_value, parse_flex_direction, parse_flex_factor, parse_flex_wrap, parse_sizing,
};

/// The three longhands a `flex` value sets.
#[derive(Clone, Copy)]
pub struct Flexibility {
    pub grow: FlexFactor,
    pub shrink: FlexFactor,
    pub basis: Sizing,
}

impl Flexibility {
    const fn new((grow, shrink): (FlexFactor, FlexFactor), basis: Sizing) -> Self {
        Self {
            grow,
            shrink,
            basis,
        }
    }
}

/// `none | auto | [<grow> <shrink>? || <basis>]` (§7.1.1).
///
/// An omitted factor is `1`, an omitted basis `0%`, and `auto` alone is the
/// grammar's own `1 1 auto`. A unitless `0` is a factor unless two factors
/// precede it.
#[must_use]
pub fn parse_flex(tokens: &[Token]) -> Option<Flexibility> {
    none(tokens)
        .or_else(|| factors_alone(tokens))
        .or_else(|| basis_alone(tokens))
        .or_else(|| basis_last(tokens))
        .or_else(|| basis_first(tokens))
}

fn none(tokens: &[Token]) -> Option<Flexibility> {
    let [Token::Ident(name)] = tokens else {
        return None;
    };
    name.eq_ignore_ascii_case("none")
        .then(|| Flexibility::new((FlexFactor::ZERO, FlexFactor::ZERO), Sizing::Auto))
}

fn factors(tokens: &[Token]) -> Option<(FlexFactor, FlexFactor)> {
    match tokens {
        [grow] => Some((single_factor(grow)?, FlexFactor::ONE)),
        [grow, shrink] => Some((single_factor(grow)?, single_factor(shrink)?)),
        _ => None,
    }
}

fn single_factor(token: &Token) -> Option<FlexFactor> {
    parse_flex_factor(core::slice::from_ref(token))
}

/// A `flex-basis`, which is never negative.
fn basis(token: &Token) -> Option<Sizing> {
    if matches!(token, Token::Dimension(magnitude, _, _) | Token::Percentage(magnitude) if *magnitude < 0.0)
    {
        return None;
    }
    parse_sizing(core::slice::from_ref(token))
}

fn factors_alone(tokens: &[Token]) -> Option<Flexibility> {
    let zero_percent = Sizing::Fixed(Length::Percent(0.0));
    factors(tokens).map(|pair| Flexibility::new(pair, zero_percent))
}

fn basis_alone(tokens: &[Token]) -> Option<Flexibility> {
    let [only] = tokens else {
        return None;
    };
    basis(only).map(|size| Flexibility::new((FlexFactor::ONE, FlexFactor::ONE), size))
}

fn basis_last(tokens: &[Token]) -> Option<Flexibility> {
    let (last, rest) = tokens.split_last()?;
    Some(Flexibility::new(factors(rest)?, basis(last)?))
}

fn basis_first(tokens: &[Token]) -> Option<Flexibility> {
    let (first, rest) = tokens.split_first()?;
    // No factor precedes it, so a number here is not a basis.
    if matches!(first, Token::Number(..)) {
        return None;
    }
    Some(Flexibility::new(factors(rest)?, basis(first)?))
}

/// `<flex-direction> || <flex-wrap>` (§5.3): either order, the omitted one at
/// its initial value.
#[must_use]
pub fn parse_flex_flow(tokens: &[Token]) -> Option<(FlexDirection, FlexWrap)> {
    match tokens {
        [only] => parse_flex_direction(tokens)
            .map(|direction| (direction, FlexWrap::default()))
            .or_else(|| {
                parse_flex_wrap(core::slice::from_ref(only))
                    .map(|wrap| (FlexDirection::default(), wrap))
            }),
        [first, second] => flow_pair(first, second).or_else(|| flow_pair(second, first)),
        _ => None,
    }
}

fn flow_pair(direction: &Token, wrap: &Token) -> Option<(FlexDirection, FlexWrap)> {
    Some((
        parse_flex_direction(core::slice::from_ref(direction))?,
        parse_flex_wrap(core::slice::from_ref(wrap))?,
    ))
}

/// `order` (§5.4): one integer.
#[must_use]
pub fn parse_order(tokens: &[Token]) -> Option<FlexOrder> {
    let [Token::Number(value, NumericType::Integer)] = tokens else {
        return None;
    };
    integer_value(*value).map(FlexOrder::new)
}
