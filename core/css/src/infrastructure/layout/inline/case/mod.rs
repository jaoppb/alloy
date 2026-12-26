//! `text-transform` (CSS Text L3 §2.1) over the text of a whole inline run, so
//! that the rules that look around a letter see across element boundaries:
//! Unicode's full case mappings with the language rules of `SpecialCasing`.

mod greek;

use std::borrow::Cow;
use std::collections::BTreeSet;

use unicode_segmentation::UnicodeSegmentation;

use crate::domain::computed::text_advance::TextTransform;
use crate::domain::language::Language;
use greek::GreekUppercase;

const COMBINING_DOT_ABOVE: char = '\u{307}';

/// One element's stretch of the run's text, and how it is cased.
pub(super) struct Part<'text> {
    pub(super) text: &'text str,
    pub(super) transform: TextTransform,
    pub(super) language: Option<Language>,
}

impl<'text> Part<'text> {
    pub(super) const fn untouched(text: &'text str) -> Self {
        Self {
            text,
            transform: TextTransform::None,
            language: None,
        }
    }
}

/// `text`, in `language`, as `transform` shows it. Borrows it when the
/// transform is `none`.
#[must_use]
pub fn transform_text(
    transform: TextTransform,
    language: Option<Language>,
    text: &str,
) -> Cow<'_, str> {
    if transform == TextTransform::None {
        return Cow::Borrowed(text);
    }
    let part = Part {
        text,
        transform,
        language,
    };
    cased(&[part]).pop().unwrap_or(Cow::Borrowed(text))
}

/// Each part of `parts` as its own transform shows it, read as one text.
pub(super) fn cased<'text>(parts: &[Part<'text>]) -> Vec<Cow<'text, str>> {
    if parts
        .iter()
        .all(|part| part.transform == TextTransform::None)
    {
        return parts.iter().map(|part| Cow::Borrowed(part.text)).collect();
    }
    let whole: String = parts.iter().map(|part| part.text).collect();
    let mut caser = Caser::of(&whole, parts);
    let mut start = 0;
    parts
        .iter()
        .map(|part| {
            let shown = caser.part(part, start);
            start = start.saturating_add(part.text.len());
            shown
        })
        .collect()
}

/// What casing one letter has to know about the run around it.
struct Caser<'whole> {
    whole: &'whole str,
    /// Where `capitalize` raises a letter: the first letter or digit of each
    /// word.
    titles: BTreeSet<usize>,
    /// Whether the last letter, past marks and apostrophes, had a case.
    after_cased: bool,
    /// Whether the last letter is one Lithuanian keeps a dot above.
    after_soft_dotted: bool,
    /// Whether the last letter is a Turkish capital `I` that took its dot.
    took_dot: bool,
    greek: GreekUppercase,
}

impl<'whole> Caser<'whole> {
    fn of(whole: &'whole str, parts: &[Part<'_>]) -> Self {
        let capitalizes = parts
            .iter()
            .any(|part| part.transform == TextTransform::Capitalize);
        Self {
            whole,
            titles: if capitalizes {
                titles_of(whole)
            } else {
                BTreeSet::new()
            },
            after_cased: false,
            after_soft_dotted: false,
            took_dot: false,
            greek: GreekUppercase::default(),
        }
    }

    fn part<'text>(&mut self, part: &Part<'text>, start: usize) -> Cow<'text, str> {
        let mut shown = String::with_capacity(part.text.len());
        for (offset, character) in part.text.char_indices() {
            let position = start.saturating_add(offset);
            let rest = self
                .whole
                .get(position.saturating_add(character.len_utf8())..)
                .unwrap_or_default();
            match part.transform {
                TextTransform::Uppercase => {
                    self.uppercase(character, rest, part.language, &mut shown);
                }
                TextTransform::Lowercase => {
                    self.lowercase(character, rest, part.language, &mut shown);
                }
                TextTransform::Capitalize if self.titles.contains(&position) => {
                    self.capital(position, character, rest, part.language, &mut shown);
                }
                _ => shown.push(character),
            }
            self.pass(character);
        }
        if shown == part.text {
            return Cow::Borrowed(part.text);
        }
        Cow::Owned(shown)
    }

    /// Records `character` as behind the next one.
    fn pass(&mut self, character: char) {
        self.greek.pass(character);
        if is_case_ignorable(character) {
            return;
        }
        self.after_cased = is_cased(character);
        self.after_soft_dotted = matches!(character, 'i' | 'j' | 'į' | 'і' | 'ј');
    }

    fn uppercase(
        &self,
        character: char,
        rest: &str,
        language: Option<Language>,
        shown: &mut String,
    ) {
        if is_turkic(language) && character == 'i' {
            return shown.push('İ');
        }
        let lithuanian_dot =
            is_in(language, "lt") && character == COMBINING_DOT_ABOVE && self.after_soft_dotted;
        if lithuanian_dot {
            return;
        }
        if is_in(language, "el") && self.greek.take(character, rest, shown) {
            return;
        }
        shown.extend(character.to_uppercase());
    }

    fn lowercase(
        &mut self,
        character: char,
        rest: &str,
        language: Option<Language>,
        shown: &mut String,
    ) {
        if character == 'Σ' {
            return shown.push(self.sigma(rest));
        }
        if is_turkic(language) && self.turkic_lowercase(character, rest, shown) {
            return;
        }
        if is_in(language, "lt") && lithuanian_lowercase(character, rest, shown) {
            return;
        }
        shown.extend(character.to_lowercase());
    }

    /// The final form ends a word that has a letter before it.
    fn sigma(&self, rest: &str) -> char {
        let followed = rest
            .chars()
            .find(|&next| !is_case_ignorable(next))
            .is_some_and(is_cased);
        if self.after_cased && !followed {
            'ς'
        } else {
            'σ'
        }
    }

    /// Turkish and Azeri tell a dotted `i` from a dotless one in both cases.
    fn turkic_lowercase(&mut self, character: char, rest: &str, shown: &mut String) -> bool {
        match character {
            'I' if rest.starts_with(COMBINING_DOT_ABOVE) => {
                self.took_dot = true;
                shown.push('i');
            }
            'I' => shown.push('ı'),
            'İ' => shown.push('i'),
            COMBINING_DOT_ABOVE if self.took_dot => self.took_dot = false,
            _ => return false,
        }
        true
    }

    /// The first letter of a word, in title case; Dutch raises the `j` of a
    /// leading `ij` with it.
    fn capital(
        &mut self,
        position: usize,
        character: char,
        rest: &str,
        language: Option<Language>,
        shown: &mut String,
    ) {
        if is_turkic(language) && character == 'i' {
            return shown.push('İ');
        }
        let dutch = is_in(language, "nl") && matches!(character, 'i' | 'I');
        if dutch && rest.starts_with(['j', 'J']) {
            self.titles
                .insert(position.saturating_add(character.len_utf8()));
        }
        title_case(character, shown);
    }
}

/// The first letter or digit of each word of `text`.
fn titles_of(text: &str) -> BTreeSet<usize> {
    text.split_word_bound_indices()
        .filter_map(|(start, word)| {
            let first = word
                .char_indices()
                .find(|(_, letter)| letter.is_alphanumeric());
            first.map(|(offset, _)| start.saturating_add(offset))
        })
        .collect()
}

/// The title case of `character`: the digraphs have one of their own, and a
/// letter whose capital is several raises only the first.
fn title_case(character: char, shown: &mut String) {
    let digraph = match character {
        'Ǆ' | 'ǅ' | 'ǆ' => Some('ǅ'),
        'Ǉ' | 'ǈ' | 'ǉ' => Some('ǈ'),
        'Ǌ' | 'ǋ' | 'ǌ' => Some('ǋ'),
        'Ǳ' | 'ǲ' | 'ǳ' => Some('ǲ'),
        // Georgian's capitals are for whole words, not for their first letter.
        'ა'..='ჿ' => Some(character),
        _ => None,
    };
    if let Some(title) = digraph {
        return shown.push(title);
    }
    let mut capitals = character.to_uppercase();
    shown.extend(capitals.next());
    shown.extend(capitals.flat_map(char::to_lowercase));
}

/// Lithuanian keeps the dot of a lowercase `i` under another accent.
fn lithuanian_lowercase(character: char, rest: &str, shown: &mut String) -> bool {
    let accented = match character {
        'Ì' => Some('\u{300}'),
        'Í' => Some('\u{301}'),
        'Ĩ' => Some('\u{303}'),
        _ => None,
    };
    if let Some(accent) = accented {
        shown.extend(['i', COMBINING_DOT_ABOVE, accent]);
        return true;
    }
    let has_accent_above = rest.starts_with(|next| matches!(next, '\u{300}'..='\u{314}'));
    if !matches!(character, 'I' | 'J' | 'Į') || !has_accent_above {
        return false;
    }
    shown.extend(character.to_lowercase());
    shown.push(COMBINING_DOT_ABOVE);
    true
}

fn is_in(language: Option<Language>, subtag: &str) -> bool {
    language.is_some_and(|language| language.is(subtag))
}

fn is_turkic(language: Option<Language>) -> bool {
    is_in(language, "tr") || is_in(language, "az")
}

const fn is_cased(character: char) -> bool {
    character.is_lowercase()
        || character.is_uppercase()
        || matches!(character, 'ǅ' | 'ǈ' | 'ǋ' | 'ǲ')
}

/// What the casing context looks past: marks, apostrophes, the punctuation
/// inside a word and invisible characters.
const fn is_case_ignorable(character: char) -> bool {
    matches!(
        character,
        '\'' | '’' | '.' | ':' | '·' | '\u{ad}' | '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200f}'
    )
}
