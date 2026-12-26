//! Which characters stay with the one before them when text is spaced: the
//! unit of `letter-spacing` is a letter with its marks, not a code point.
//!
//! This covers the combining mark blocks, joiners, variation selectors and
//! emoji modifiers. It is not UAX #29: marks of scripts outside these blocks
//! count as letters of their own (MANIFEST, "Inline formatting
//! simplifications").

/// Joins the character after it into its own cluster.
const ZERO_WIDTH_JOINER: char = '\u{200D}';

/// Whether `character`, coming after `previous`, belongs to its cluster.
pub(super) const fn extends_cluster(previous: char, character: char) -> bool {
    previous == ZERO_WIDTH_JOINER
        || matches!(
            character,
            '\u{0300}'..='\u{036F}'
                | '\u{0483}'..='\u{0489}'
                | '\u{0591}'..='\u{05BD}'
                | '\u{0610}'..='\u{061A}'
                | '\u{064B}'..='\u{065F}'
                | '\u{1AB0}'..='\u{1AFF}'
                | '\u{1DC0}'..='\u{1DFF}'
                | '\u{200C}'..='\u{200D}'
                | '\u{20D0}'..='\u{20FF}'
                | '\u{3099}'..='\u{309A}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FE20}'..='\u{FE2F}'
                | '\u{1F3FB}'..='\u{1F3FF}'
        )
}
