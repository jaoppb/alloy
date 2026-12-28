//! Greek uppercase drops accents and breathings (CSS Text L3 §2.1): the
//! dialytika stays, the disjunctive `ή` keeps its accent, and a vowel that
//! only the accent kept apart from the one before it gains a dialytika.

const COMBINING_ACUTE: char = '\u{301}';
const COMBINING_DIALYTIKA: char = '\u{308}';
const COMBINING_IOTA: char = '\u{345}';

/// What the letters passed so far mean for the next one.
#[derive(Default)]
pub(super) struct GreekUppercase {
    after_greek: bool,
    after_letter: bool,
    /// The last vowel lost an accent, so an `ι` or `υ` after it would read as
    /// its diphthong.
    after_accent: bool,
}

impl GreekUppercase {
    pub(super) fn pass(&mut self, character: char) {
        if is_mark(character) {
            self.after_accent |= self.after_greek && is_accent(character);
            return;
        }
        self.after_greek = matches!(character, '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}');
        self.after_letter = character.is_alphabetic();
        self.after_accent = unaccented(character).is_some_and(|plain| plain.accented);
    }

    /// Writes `character`, followed by `rest`, when the Greek rules change it.
    pub(super) fn take(&self, character: char, rest: &str, shown: &mut String) -> bool {
        if is_mark(character) {
            return self.after_greek && take_mark(character, shown);
        }
        let alone = !self.after_letter;
        let disjunctive = matches!(character, 'ή' | 'Ή') && alone && ends_word(rest);
        let decomposed =
            character == 'η' && alone && rest.strip_prefix(COMBINING_ACUTE).is_some_and(ends_word);
        if disjunctive || decomposed {
            shown.push('Ή');
            return true;
        }
        if self.after_accent && matches!(character, 'ι' | 'υ') {
            shown.push(if character == 'ι' { 'Ϊ' } else { 'Ϋ' });
            return true;
        }
        let Some(plain) = unaccented(character) else {
            return false;
        };
        shown.push(plain.capital);
        if plain.iota {
            shown.push('Ι');
        }
        true
    }
}

fn ends_word(rest: &str) -> bool {
    !rest.starts_with(char::is_alphabetic)
}

const fn is_mark(character: char) -> bool {
    matches!(character, '\u{300}'..='\u{36f}')
}

const fn is_accent(character: char) -> bool {
    matches!(character, '\u{300}' | '\u{301}' | '\u{342}')
}

/// Writes a combining mark on a Greek letter as uppercase keeps it.
fn take_mark(mark: char, shown: &mut String) -> bool {
    match mark {
        '\u{300}' | '\u{301}' | '\u{303}' | '\u{313}' | '\u{314}' | '\u{342}' => {}
        '\u{344}' => shown.push(COMBINING_DIALYTIKA),
        COMBINING_IOTA => shown.push('Ι'),
        _ => return false,
    }
    true
}

/// The capital an accented Greek letter takes.
#[derive(Clone, Copy)]
struct Plain {
    capital: char,
    /// Whether an iota written below it follows it.
    iota: bool,
    /// Whether it lost an accent, and had no dialytika.
    accented: bool,
}

const fn plain(capital: char, iota: bool, accented: bool) -> Plain {
    Plain {
        capital,
        iota,
        accented,
    }
}

/// `character` without its accents and breathings, for a precomposed letter
/// that has some.
const fn unaccented(character: char) -> Option<Plain> {
    Some(match character {
        'ά'
        | 'Ά'
        | '\u{1f00}'..='\u{1f0f}'
        | '\u{1f70}'..='\u{1f71}'
        | '\u{1fb6}'
        | '\u{1fba}'..='\u{1fbb}' => plain('Α', false, true),
        'έ' | 'Έ' | '\u{1f10}'..='\u{1f1f}' | '\u{1f72}'..='\u{1f73}' | '\u{1fc8}'..='\u{1fc9}' => {
            plain('Ε', false, true)
        }
        'ή'
        | 'Ή'
        | '\u{1f20}'..='\u{1f2f}'
        | '\u{1f74}'..='\u{1f75}'
        | '\u{1fc6}'
        | '\u{1fca}'..='\u{1fcb}' => plain('Η', false, true),
        'ί'
        | 'Ί'
        | '\u{1f30}'..='\u{1f3f}'
        | '\u{1f76}'..='\u{1f77}'
        | '\u{1fd6}'
        | '\u{1fda}'..='\u{1fdb}' => plain('Ι', false, true),
        'ό' | 'Ό' | '\u{1f40}'..='\u{1f4f}' | '\u{1f78}'..='\u{1f79}' | '\u{1ff8}'..='\u{1ff9}' => {
            plain('Ο', false, true)
        }
        'ύ'
        | 'Ύ'
        | '\u{1f50}'..='\u{1f5f}'
        | '\u{1f7a}'..='\u{1f7b}'
        | '\u{1fe6}'
        | '\u{1fea}'..='\u{1feb}' => plain('Υ', false, true),
        'ώ'
        | 'Ώ'
        | '\u{1f60}'..='\u{1f6f}'
        | '\u{1f7c}'..='\u{1f7d}'
        | '\u{1ff6}'
        | '\u{1ffa}'..='\u{1ffb}' => plain('Ω', false, true),
        'ΐ' | '\u{1fd2}'..='\u{1fd3}' | '\u{1fd7}' => plain('Ϊ', false, false),
        'ΰ' | '\u{1fe2}'..='\u{1fe3}' | '\u{1fe7}' => plain('Ϋ', false, false),
        '\u{1f80}'..='\u{1f8f}' | '\u{1fb2}'..='\u{1fb4}' | '\u{1fb7}' | '\u{1fbc}' => {
            plain('Α', true, true)
        }
        '\u{1f90}'..='\u{1f9f}' | '\u{1fc2}'..='\u{1fc4}' | '\u{1fc7}' | '\u{1fcc}' => {
            plain('Η', true, true)
        }
        '\u{1fa0}'..='\u{1faf}' | '\u{1ff2}'..='\u{1ff4}' | '\u{1ff7}' | '\u{1ffc}' => {
            plain('Ω', true, true)
        }
        '\u{1fe4}'..='\u{1fe5}' | '\u{1fec}' => plain('Ρ', false, false),
        _ => return None,
    })
}
