//! Where a value opens a `var()` call (CSS Variables L1 §3).
//!
//! The one predicate for "is this a `var()`": asking whether a value carries a
//! reference and substituting it must never disagree.

use core::str::CharIndices;

use crate::domain::identifier::is_identifier_char;

/// The text that opens a `var()` call, matched ASCII case-insensitively
/// (CSS Values L4 §2: function names are).
pub const VAR_FUNCTION_OPENING: &str = "var(";

#[derive(Clone, Copy)]
enum Quoting {
    Outside,
    Inside(char),
}

impl Quoting {
    const fn after(self, character: char) -> Self {
        match (self, character) {
            (Self::Outside, '"' | '\'') => Self::Inside(character),
            (Self::Inside(quote), _) if quote == character => Self::Outside,
            _ => self,
        }
    }
}

/// The byte offset of every `var(` call in a value, in order, nested calls
/// included. Text inside a string is not a call, and neither is the tail of a
/// longer function name such as `myvar(`.
pub struct VarOpenings<'text> {
    text: &'text str,
    characters: CharIndices<'text>,
    quoting: Quoting,
    previous: Option<char>,
}

impl<'text> VarOpenings<'text> {
    pub fn new(text: &'text str) -> Self {
        Self {
            text,
            characters: text.char_indices(),
            quoting: Quoting::Outside,
            previous: None,
        }
    }

    fn opens_at(&self, index: usize) -> bool {
        let outside_string = matches!(self.quoting, Quoting::Outside);
        let starts_name = !self.previous.is_some_and(is_identifier_char);
        outside_string && starts_name && self.spells_opening(index)
    }

    fn spells_opening(&self, index: usize) -> bool {
        let end = index.saturating_add(VAR_FUNCTION_OPENING.len());
        self.text
            .get(index..end)
            .is_some_and(|head| head.eq_ignore_ascii_case(VAR_FUNCTION_OPENING))
    }
}

impl Iterator for VarOpenings<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        while let Some((index, character)) = self.characters.next() {
            let opens = self.opens_at(index);
            self.quoting = self.quoting.after(character);
            self.previous = Some(character);
            if opens {
                return Some(index);
            }
        }
        None
    }
}
