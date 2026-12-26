//! [`Motion`] — where a caret key goes.

use super::text_units;

/// A destination of the caret, relative to where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    /// The start of the word before.
    WordLeft,
    /// The end of the word after.
    WordEnd,
    /// The start of the next word, which is how Windows moves forward.
    NextWord,
    Start,
    End,
}

impl Motion {
    pub(crate) fn destination(self, text: &str, caret: usize) -> usize {
        match self {
            Self::Left => text_units::previous_grapheme(text, caret),
            Self::Right => text_units::next_grapheme(text, caret),
            Self::WordLeft => text_units::word_left(text, caret),
            Self::WordEnd => text_units::word_end(text, caret),
            Self::NextWord => text_units::next_word(text, caret),
            Self::Start => 0,
            Self::End => text.len(),
        }
    }
}
