//! The tag the tokenizer is currently assembling, and the rules that finish it.

use crate::domain::attribute::{AttributeEntry, AttributeList, AttributeName, AttributeValue};
use crate::domain::diagnostic::ParseErrorCode;
use crate::domain::limits::{
    MAX_ATTRIBUTE_NAME_BYTES, MAX_ATTRIBUTE_VALUE_BYTES, MAX_ATTRIBUTES_PER_TAG, MAX_TAG_NAME_BYTES,
};
use crate::domain::location::SourceLocation;
use crate::domain::tag::TagName;
use crate::domain::token::{TagToken, Token};
use crate::infrastructure::tokenizer::bounded::BoundedString;
use crate::infrastructure::tokenizer::cursor::Cursor;
use crate::infrastructure::tokenizer::entity::{ReferenceContext, consume_character_reference};

/// Whether the pending tag opens or closes an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TagKind {
    /// `<name ...>`
    #[default]
    Start,
    /// `</name>`
    End,
}

/// Scratch state for one tag, grouped so the state handlers share one parameter instead of seven.
#[derive(Debug)]
pub struct PendingTag {
    kind: TagKind,
    open_location: SourceLocation,
    name: BoundedString,
    attributes: AttributeList,
    attribute_name: BoundedString,
    attribute_value: BoundedString,
    attribute_location: SourceLocation,
    self_closing: bool,
}

impl Default for PendingTag {
    fn default() -> Self {
        Self::new()
    }
}

impl PendingTag {
    /// Creates empty scratch state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            kind: TagKind::Start,
            open_location: SourceLocation::initial(),
            name: BoundedString::new(MAX_TAG_NAME_BYTES),
            attributes: AttributeList::new(),
            attribute_name: BoundedString::new(MAX_ATTRIBUTE_NAME_BYTES),
            attribute_value: BoundedString::new(MAX_ATTRIBUTE_VALUE_BYTES),
            attribute_location: SourceLocation::initial(),
            self_closing: false,
        }
    }

    /// Records where the `<` that opens the next construct was read.
    pub const fn mark_open(&mut self, location: SourceLocation) {
        self.open_location = location;
    }

    /// Where the most recent `<` was read.
    #[must_use]
    pub const fn open_location(&self) -> SourceLocation {
        self.open_location
    }

    /// Starts a new tag named by `first_character`.
    pub fn begin(&mut self, kind: TagKind, first_character: char) {
        self.discard();
        self.kind = kind;
        self.name.push(first_character.to_ascii_lowercase());
    }

    /// Appends to the tag name.
    pub fn push_name_character(&mut self, character: char) {
        self.name.push(character.to_ascii_lowercase());
    }

    /// Starts a new attribute whose name begins with `first_character` at `location`.
    pub fn begin_attribute(&mut self, first_character: char, location: SourceLocation) {
        self.attribute_name.clear();
        self.start_value();
        self.attribute_name
            .push(first_character.to_ascii_lowercase());
        self.attribute_location = location;
    }

    /// Appends to the attribute name.
    pub fn push_attribute_name_character(&mut self, character: char) {
        self.attribute_name.push(character.to_ascii_lowercase());
    }

    /// Appends to the attribute value.
    pub fn push_value_character(&mut self, character: char) {
        self.attribute_value.push(character);
    }

    /// Clears the value, as every value-start transition does.
    pub fn start_value(&mut self) {
        self.attribute_value.clear();
        if self.drops_attribute() {
            self.attribute_value.refuse();
        }
    }

    /// Whether the pending attribute is lost whatever its value holds, so that
    /// none of it is collected.
    const fn drops_attribute(&self) -> bool {
        self.name.overflowed() || self.is_full() || self.attribute_name.overflowed()
    }

    const fn is_full(&self) -> bool {
        self.attributes.len() >= MAX_ATTRIBUTES_PER_TAG
    }

    /// Resolves the character reference at the `&` just read into the value.
    pub fn consume_value_reference(&mut self, cursor: &mut Cursor<'_>) {
        let mut resolved = String::new();
        consume_character_reference(cursor, &mut resolved, ReferenceContext::AttributeValue);
        self.attribute_value.push_str(&resolved);
    }

    /// Marks the tag as self-closing (`/>`).
    pub const fn mark_self_closing(&mut self) {
        self.self_closing = true;
    }

    /// Moves the pending attribute into the list; a repeated name or a broken limit is
    /// reported and the attribute dropped.
    pub fn commit_attribute(&mut self, cursor: &mut Cursor<'_>) {
        if self.attribute_name.is_unused() {
            return;
        }
        let broken_limit = self.broken_attribute_limit();
        let raw_name = self.attribute_name.take();
        let value = self.attribute_value.take();
        // The whole tag is dropped, and reported, when it is finished.
        if self.name.overflowed() {
            return;
        }
        if let Some(code) = broken_limit {
            cursor.report(code, self.attribute_location);
            return;
        }
        // WHATWG keeps such an attribute; this crate drops it, loudly (ADR-0024).
        let Ok(name) = AttributeName::new(&raw_name) else {
            cursor.report(
                ParseErrorCode::InvalidAttributeName,
                self.attribute_location,
            );
            return;
        };
        let value = AttributeValue::new(value);
        let entry = AttributeEntry::new(name, value, self.attribute_location);
        if let Err(duplicate) = self.attributes.insert(entry) {
            cursor.report(
                ParseErrorCode::DuplicateAttribute,
                duplicate.entry().location(),
            );
        }
    }

    /// The count comes first: a full tag refuses its values unread.
    fn broken_attribute_limit(&self) -> Option<ParseErrorCode> {
        if self.is_full() {
            return Some(ParseErrorCode::TooManyAttributes);
        }
        if self.attribute_name.overflowed() {
            return Some(ParseErrorCode::AttributeNameTooLong);
        }
        self.attribute_value
            .overflowed()
            .then_some(ParseErrorCode::AttributeValueTooLong)
    }

    /// Drops everything collected so far (an unfinished or invalid tag).
    pub fn discard(&mut self) {
        self.name.clear();
        self.attributes = AttributeList::new();
        self.attribute_name.clear();
        self.attribute_value.clear();
        self.self_closing = false;
    }

    fn drop_tag(&mut self, cursor: &mut Cursor<'_>, code: ParseErrorCode) -> Option<Token> {
        cursor.report(code, self.open_location);
        self.discard();
        None
    }

    /// Builds the token for the finished tag, or reports why there is none.
    pub fn finish(&mut self, cursor: &mut Cursor<'_>) -> Option<Token> {
        if self.name.overflowed() {
            return self.drop_tag(cursor, ParseErrorCode::TagNameTooLong);
        }
        let name = self.name.take();
        let Ok(tag_name) = TagName::new(&name) else {
            return self.drop_tag(cursor, ParseErrorCode::InvalidTagName);
        };
        let attributes = core::mem::take(&mut self.attributes);
        let self_closing = core::mem::take(&mut self.self_closing);
        match self.kind {
            TagKind::Start => Some(Token::StartTag(TagToken::new(
                tag_name,
                attributes,
                self_closing,
                self.open_location,
            ))),
            TagKind::End => {
                if !attributes.is_empty() {
                    cursor.report(ParseErrorCode::EndTagWithAttributes, self.open_location);
                }
                Some(Token::EndTag(TagToken::new(
                    tag_name,
                    AttributeList::new(),
                    false,
                    self.open_location,
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value_collected_after(tag: &mut PendingTag) -> String {
        tag.start_value();
        tag.push_value_character('v');
        tag.attribute_value.take()
    }

    #[test]
    fn the_value_of_an_attribute_that_will_be_dropped_is_not_collected() {
        let mut long_tag = PendingTag::new();
        long_tag.begin(TagKind::Start, 'a');
        for _ in 0..MAX_TAG_NAME_BYTES {
            long_tag.push_name_character('a');
        }
        assert_eq!(value_collected_after(&mut long_tag), "");

        let mut long_attribute = PendingTag::new();
        long_attribute.begin_attribute('a', SourceLocation::initial());
        for _ in 0..MAX_ATTRIBUTE_NAME_BYTES {
            long_attribute.push_attribute_name_character('a');
        }
        assert_eq!(value_collected_after(&mut long_attribute), "");

        assert_eq!(value_collected_after(&mut PendingTag::new()), "v");
    }
}
