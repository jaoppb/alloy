//! [`PastedText`] — what the address bar takes from a clipboard (#498).

use window::InputText;

/// Clipboard text made fit for the address bar.
///
/// The text is untrusted. Line breaks, tabs and every other control character,
/// and the characters that reorder how text is shown (bidirectional controls),
/// are removed, joining the lines of a wrapped address; surrounding spaces are
/// trimmed. A result over [`PastedText::MAX_BYTES`] is refused whole rather than
/// cut, since a shortened address is a different address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PastedText {
    /// Something to insert.
    Insert(InputText),
    /// Nothing was left to insert.
    Empty,
    /// More than [`PastedText::MAX_BYTES`].
    TooLong,
}

impl PastedText {
    /// The longest paste taken, in bytes of UTF-8 after cleaning.
    pub const MAX_BYTES: usize = 32 * 1024;

    #[must_use]
    pub fn clean(raw: &str) -> Self {
        let kept: String = raw
            .chars()
            .filter(|&character| !is_dropped(character))
            .collect();
        let trimmed = kept.trim();
        if trimmed.len() > Self::MAX_BYTES {
            return Self::TooLong;
        }
        InputText::new(trimmed).map_or(Self::Empty, Self::Insert)
    }
}

/// Controls, the line and paragraph separators, and Unicode's `Bidi_Control`.
const fn is_dropped(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

#[cfg(test)]
mod tests;
