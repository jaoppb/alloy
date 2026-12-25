//! Where a value opens a `var()` call (CSS Variables L1 §3).
//!
//! The one predicate for "is this a `var()`": asking whether a value carries a
//! reference and substituting it must never disagree.

use crate::domain::identifier::is_identifier_char;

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

/// A character outside any string that shapes `var()` calls.
#[derive(Clone, Copy)]
pub enum Punctuation {
    /// The `(` of `var(`, matched ASCII case-insensitively (CSS Values L4 §9:
    /// function names are). The tail of a longer name such as `myvar(` is not
    /// one.
    OpensCall,
    /// Any other `(`.
    Opens,
    Closes,
    Comma,
}

/// The [`Punctuation`] of a value with its byte offsets, reading each
/// character once.
pub struct PunctuationScanner<I> {
    characters: I,
    quoting: Quoting,
    /// The last four characters read, newest last.
    recent: [Option<char>; 4],
}

impl<I: Iterator<Item = (usize, char)>> PunctuationScanner<I> {
    pub(crate) const fn new(characters: I) -> Self {
        Self {
            characters,
            quoting: Quoting::Outside,
            recent: [None; 4],
        }
    }

    fn read(&mut self, character: char) -> Option<Punctuation> {
        let punctuation = match (self.quoting, character) {
            (Quoting::Outside, '(') if self.follows_var() => Some(Punctuation::OpensCall),
            (Quoting::Outside, '(') => Some(Punctuation::Opens),
            (Quoting::Outside, ')') => Some(Punctuation::Closes),
            (Quoting::Outside, ',') => Some(Punctuation::Comma),
            _ => None,
        };
        self.quoting = self.quoting.after(character);
        let [_, second, third, fourth] = self.recent;
        self.recent = [second, third, fourth, Some(character)];
        punctuation
    }

    fn follows_var(&self) -> bool {
        let [before, Some('v' | 'V'), Some('a' | 'A'), Some('r' | 'R')] = self.recent else {
            return false;
        };
        !before.is_some_and(is_identifier_char)
    }
}

impl<I: Iterator<Item = (usize, char)>> Iterator for PunctuationScanner<I> {
    type Item = (usize, Punctuation);

    fn next(&mut self) -> Option<Self::Item> {
        while let Some((index, character)) = self.characters.next() {
            let Some(punctuation) = self.read(character) else {
                continue;
            };
            return Some((index, punctuation));
        }
        None
    }
}

/// Whether `text` carries a `var()` call outside its strings.
pub fn contains_var_call(text: &str) -> bool {
    PunctuationScanner::new(text.char_indices())
        .any(|(_, punctuation)| matches!(punctuation, Punctuation::OpensCall))
}
