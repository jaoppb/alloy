//! The text of a numbered marker (CSS Counter Styles L3 §6).

use crate::domain::computed::list_style::ListStyleType;

/// The roman numerals, largest first.
const ROMAN: [(i32, &str); 13] = [
    (1000, "m"),
    (900, "cm"),
    (500, "d"),
    (400, "cd"),
    (100, "c"),
    (90, "xc"),
    (50, "l"),
    (40, "xl"),
    (10, "x"),
    (9, "ix"),
    (5, "v"),
    (4, "iv"),
    (1, "i"),
];

/// The largest number roman numerals write.
const ROMAN_MAXIMUM: i32 = 3999;

const LATIN: &str = "abcdefghijklmnopqrstuvwxyz";
const GREEK: &str = "αβγδεζηθικλμνξοπρστυφχψω";

/// What the marker of item `number` reads, suffix included; `None` for a style
/// that shows no text.
pub fn counter_text(style: &ListStyleType, number: i32) -> Option<String> {
    let representation = match style {
        ListStyleType::Text(text) => return Some(text.to_string()),
        ListStyleType::Decimal => number.to_string(),
        ListStyleType::DecimalLeadingZero => leading_zero(number),
        ListStyleType::LowerAlpha => alphabetic(number, LATIN),
        ListStyleType::UpperAlpha => alphabetic(number, LATIN).to_ascii_uppercase(),
        ListStyleType::LowerRoman => roman(number),
        ListStyleType::UpperRoman => roman(number).to_ascii_uppercase(),
        ListStyleType::LowerGreek => alphabetic(number, GREEK),
        _ => return None,
    };
    Some(format!("{representation}. "))
}

/// Padded to two characters, a minus sign counting as one.
fn leading_zero(number: i32) -> String {
    format!("{number:02}")
}

/// Bijective numbering over `alphabet` (`a`…`z`, `aa`…), `decimal` below 1.
fn alphabetic(number: i32, alphabet: &str) -> String {
    let symbols: Vec<char> = alphabet.chars().collect();
    let mut remaining = match u32::try_from(number) {
        Ok(positive) if positive > 0 => positive,
        _ => return number.to_string(),
    };
    let base = u32::try_from(symbols.len()).unwrap_or(u32::MAX);
    let mut digits: Vec<char> = Vec::new();
    while remaining > 0 {
        remaining = remaining.saturating_sub(1);
        let digit = remaining.checked_rem(base).unwrap_or(0);
        let index = usize::try_from(digit).unwrap_or(0);
        digits.extend(symbols.get(index).copied());
        remaining = remaining.checked_div(base).unwrap_or(0);
    }
    digits.iter().rev().collect()
}

/// Roman numerals, `decimal` outside 1–3999.
fn roman(number: i32) -> String {
    if !(1..=ROMAN_MAXIMUM).contains(&number) {
        return number.to_string();
    }
    let mut remaining = number;
    let mut numeral = String::new();
    for (value, symbol) in ROMAN {
        while remaining >= value {
            numeral.push_str(symbol);
            remaining = remaining.saturating_sub(value);
        }
    }
    numeral
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(style: &ListStyleType, number: i32) -> String {
        counter_text(style, number).unwrap_or_default()
    }

    #[test]
    fn decimals_carry_a_suffix_and_pad_to_two_characters() {
        assert_eq!(text(&ListStyleType::Decimal, 7), "7. ");
        assert_eq!(text(&ListStyleType::DecimalLeadingZero, 7), "07. ");
        assert_eq!(text(&ListStyleType::DecimalLeadingZero, -7), "-7. ");
        assert_eq!(text(&ListStyleType::DecimalLeadingZero, 100), "100. ");
    }

    #[test]
    fn letters_continue_past_the_alphabet() {
        assert_eq!(text(&ListStyleType::LowerAlpha, 26), "z. ");
        assert_eq!(text(&ListStyleType::UpperAlpha, 27), "AA. ");
        assert_eq!(text(&ListStyleType::LowerGreek, 25), "αα. ");
        assert_eq!(text(&ListStyleType::LowerAlpha, 0), "0. ");
    }

    #[test]
    fn roman_falls_back_to_decimal_out_of_range() {
        assert_eq!(text(&ListStyleType::LowerRoman, 1994), "mcmxciv. ");
        assert_eq!(text(&ListStyleType::UpperRoman, 3999), "MMMCMXCIX. ");
        assert_eq!(text(&ListStyleType::UpperRoman, 4000), "4000. ");
        assert_eq!(text(&ListStyleType::LowerRoman, -3), "-3. ");
    }

    #[test]
    fn the_extremes_neither_overflow_nor_loop() {
        assert_eq!(text(&ListStyleType::Decimal, i32::MIN), "-2147483648. ");
        assert_eq!(text(&ListStyleType::LowerAlpha, i32::MAX).len(), 9);
    }
}
