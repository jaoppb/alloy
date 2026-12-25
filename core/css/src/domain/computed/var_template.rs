//! A value parsed into its `var()` calls (CSS Variables L1 §3).
//!
//! Parsing is a single pass and walking the template never searches the text
//! again, so each reading of a value costs linear time (#457); the cascade
//! reads one a few times over. The calls are a flat list rather than a tree of owners:
//! neither walking nor dropping a template recurses, however deep it nests.

use core::ops::Range;

use crate::domain::computed::var_openings::{Punctuation, PunctuationScanner};

/// The bytes of `var` before a call's `(`.
const FUNCTION_NAME_BYTES: usize = 3;

/// One `var(` of a value, by byte offsets.
struct Call {
    start: usize,
    arguments_start: usize,
    /// The first comma of its own arguments.
    comma: Option<usize>,
    /// Its closing parenthesis, `None` when the value never closes it.
    close: Option<usize>,
    /// The index of the first call not nested in this one; set on closing.
    after: usize,
}

impl Call {
    const fn opening_at(parenthesis: usize) -> Self {
        Self {
            start: parenthesis.saturating_sub(FUNCTION_NAME_BYTES),
            arguments_start: parenthesis.saturating_add(1),
            comma: None,
            close: None,
            after: 0,
        }
    }
}

/// The calls found so far and the parentheses still open.
#[derive(Default)]
struct Pairing {
    calls: Vec<Call>,
    /// Innermost last; the call's index when the parenthesis opened one.
    open: Vec<Option<usize>>,
}

impl Pairing {
    fn read(&mut self, index: usize, punctuation: Punctuation) {
        match punctuation {
            Punctuation::OpensCall => {
                self.open.push(Some(self.calls.len()));
                self.calls.push(Call::opening_at(index));
            }
            Punctuation::Opens => self.open.push(None),
            Punctuation::Closes => self.close(index),
            Punctuation::Comma => self.split(index),
        }
    }

    fn close(&mut self, index: usize) {
        let Some(Some(innermost)) = self.open.pop() else {
            return;
        };
        let after = self.calls.len();
        let Some(call) = self.calls.get_mut(innermost) else {
            return;
        };
        call.close = Some(index);
        call.after = after;
    }

    fn split(&mut self, index: usize) {
        let Some(Some(innermost)) = self.open.last().copied() else {
            return;
        };
        let Some(call) = self.calls.get_mut(innermost) else {
            return;
        };
        call.comma = call.comma.or(Some(index));
    }
}

/// The `var()` calls of one value, outside its strings.
pub struct VarTemplate<'text> {
    text: &'text str,
    /// In the order they open, so a call's nested calls follow it.
    calls: Vec<Call>,
}

impl<'text> VarTemplate<'text> {
    pub fn parse(text: &'text str) -> Self {
        Self::from_characters(text, text.char_indices())
    }

    /// `characters` are `text`'s own, the only reading of it the parse does.
    fn from_characters(text: &'text str, characters: impl Iterator<Item = (usize, char)>) -> Self {
        let mut pairing = Pairing::default();
        for (index, punctuation) in PunctuationScanner::new(characters) {
            pairing.read(index, punctuation);
        }
        Self {
            text,
            calls: pairing.calls,
        }
    }

    /// The name each closed call asks for, as written, nested calls included
    /// and in order.
    pub fn names(&self) -> impl Iterator<Item = &'text str> + '_ {
        self.calls.iter().filter_map(|call| {
            let close = call.close?;
            Some(self.name_of(call, close))
        })
    }

    /// The whole value, to be walked.
    pub const fn whole(&self) -> Segment {
        Segment {
            span: 0..self.text.len(),
            calls: 0..self.calls.len(),
        }
    }

    /// The next call of `segment`, or `None` when only
    /// [`rest`](Self::rest) is left of it.
    ///
    /// # Errors
    ///
    /// [`UnclosedCall`] when the value ends before the call does.
    pub fn next_call(&self, segment: &mut Segment) -> Result<Option<VarCall<'text>>, UnclosedCall> {
        if segment.calls.is_empty() {
            return Ok(None);
        }
        let index = segment.calls.start;
        let Some(call) = self.calls.get(index) else {
            return Ok(None);
        };
        let close = call.close.ok_or(UnclosedCall)?;
        let preceding = self.slice(segment.span.start..call.start);
        segment.span.start = close.saturating_add(1);
        segment.calls.start = call.after;
        Ok(Some(VarCall {
            preceding,
            name: self.name_of(call, close),
            fallback: call.comma.map(|comma| Segment {
                span: self.trimmed(comma.saturating_add(1)..close),
                calls: index.saturating_add(1)..call.after,
            }),
        }))
    }

    /// The text of `segment` after the last call handed out.
    pub fn rest(&self, segment: &Segment) -> &'text str {
        self.slice(segment.span.clone())
    }

    fn name_of(&self, call: &Call, close: usize) -> &'text str {
        let end = call.comma.unwrap_or(close);
        self.slice(call.arguments_start..end).trim()
    }

    fn trimmed(&self, span: Range<usize>) -> Range<usize> {
        let raw = self.slice(span.clone());
        let leading = raw.len().saturating_sub(raw.trim_start().len());
        let start = span.start.saturating_add(leading);
        start..start.saturating_add(raw.trim().len())
    }

    fn slice(&self, span: Range<usize>) -> &'text str {
        self.text.get(span).unwrap_or_default()
    }
}

/// The part of a [`VarTemplate`] still to be walked: its whole value or one
/// fallback.
pub struct Segment {
    span: Range<usize>,
    calls: Range<usize>,
}

/// One `var()` call, and the text before it since the previous one.
pub struct VarCall<'text> {
    pub preceding: &'text str,
    pub name: &'text str,
    pub fallback: Option<Segment>,
}

/// A `var(` whose closing parenthesis never comes.
#[derive(Debug)]
pub struct UnclosedCall;

#[cfg(test)]
mod tests {
    use super::VarTemplate;

    /// How many characters parsing `levels` nested fallbacks reads, with the
    /// value's own length.
    fn characters_read(levels: usize) -> (usize, usize) {
        let value = format!("{}red{}", "var(--n,".repeat(levels), ")".repeat(levels));
        let mut read = 0_usize;
        let characters = value
            .char_indices()
            .inspect(|_| read = read.saturating_add(1));
        let template = VarTemplate::from_characters(&value, characters);
        assert_eq!(template.names().count(), levels);
        (read, value.chars().count())
    }

    #[test]
    fn parsing_reads_each_character_once_however_deep_the_nesting() {
        let (read, length) = characters_read(4_000);
        let (doubled_read, doubled_length) = characters_read(8_000);
        assert_eq!(read, length);
        assert_eq!(doubled_read, doubled_length);
        assert!(doubled_read <= read.saturating_mul(2));
    }
}
