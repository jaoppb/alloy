//! Where a line may break between two characters of an inline run (CSS Text L3
//! §5): the Unicode line breaking algorithm over the text of the whole run,
//! never inside a grapheme cluster, bent by `white-space`, `word-break` and
//! `overflow-wrap`.

use unicode_linebreak::linebreaks;
use unicode_segmentation::UnicodeSegmentation;

use crate::domain::computed::inline_style::WhiteSpace;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::computed::text_advance::{OverflowWrap, WordBreak};

/// What stands before a piece of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Join {
    /// No break: the piece stays with what precedes it.
    Held,
    /// A soft wrap opportunity.
    Soft,
    /// A break taken only when what it splits does not fit on a line of its
    /// own (CSS Text L3 §5.5).
    Emergency {
        /// Whether it narrows the min-content width: `anywhere` does,
        /// `break-word` does not.
        in_min_content: bool,
    },
}

/// The properties of one element that rule a break between two characters.
#[derive(Clone, Copy)]
pub(super) struct Rules {
    white_space: WhiteSpace,
    word_break: WordBreak,
    overflow_wrap: OverflowWrap,
}

impl Rules {
    pub(super) const fn of(style: &ComputedStyle) -> Self {
        let advance = style.text_advance();
        Self {
            white_space: style.white_space(),
            word_break: advance.word_break(),
            overflow_wrap: advance.overflow_wrap(),
        }
    }

    /// The emergency break these rules allow between any two clusters.
    const fn emergency(self) -> Join {
        match (self.word_break, self.overflow_wrap) {
            (WordBreak::BreakWord, _) | (_, OverflowWrap::Anywhere) => Join::Emergency {
                in_min_content: true,
            },
            (_, OverflowWrap::BreakWord) => Join::Emergency {
                in_min_content: false,
            },
            _ => Join::Held,
        }
    }
}

const CLUSTER: u8 = 1;
const OPPORTUNITY: u8 = 2;

/// The cluster boundaries and Unicode break opportunities of one run's text,
/// by byte offset.
pub(super) struct Boundaries<'text> {
    text: &'text str,
    flags: Vec<u8>,
}

impl<'text> Boundaries<'text> {
    pub(super) fn of(text: &'text str) -> Self {
        let mut flags = vec![0_u8; text.len().saturating_add(1)];
        for (start, _) in text.grapheme_indices(true) {
            mark(&mut flags, start, CLUSTER);
        }
        for (position, _) in linebreaks(text) {
            mark(&mut flags, position, OPPORTUNITY);
        }
        Self { text, flags }
    }

    /// Whether a grapheme cluster starts at `position`.
    pub(super) fn starts_cluster(&self, position: usize) -> bool {
        self.has(position, CLUSTER)
    }

    fn has(&self, position: usize, flag: u8) -> bool {
        self.flags
            .get(position)
            .is_some_and(|bits| bits & flag != 0)
    }

    /// The break before the character at `position`. `space` rules the space
    /// that ends there, when one does (CSS Text L3 §5.1: a break at a space
    /// obeys that space's `white-space`); `common` rules any other place, being
    /// those of the nearest element holding both sides.
    pub(super) fn join(&self, position: usize, space: Option<Rules>, common: Rules) -> Join {
        let after = self
            .text
            .get(position..)
            .and_then(|rest| rest.chars().next());
        if after.is_some_and(is_breaking_space) {
            return Join::Held;
        }
        if let Some(space) = space {
            let wraps = space.white_space.allows_soft_wrap() && self.has(position, OPPORTUNITY);
            return if wraps { Join::Soft } else { Join::Held };
        }
        if !common.white_space.allows_soft_wrap() || !self.starts_cluster(position) {
            return Join::Held;
        }
        let between_letters = after.is_some_and(char::is_alphanumeric)
            && self
                .cluster_before(position)
                .is_some_and(char::is_alphanumeric);
        match common.word_break {
            WordBreak::BreakAll if between_letters => return Join::Soft,
            WordBreak::KeepAll if between_letters => return common.emergency(),
            _ => {}
        }
        if self.has(position, OPPORTUNITY) {
            return Join::Soft;
        }
        common.emergency()
    }

    /// The first character of the cluster that ends at `position`.
    fn cluster_before(&self, position: usize) -> Option<char> {
        let start = (0..position).rev().find(|&at| self.starts_cluster(at))?;
        self.text.get(start..)?.chars().next()
    }
}

fn mark(flags: &mut [u8], position: usize, flag: u8) {
    if let Some(bits) = flags.get_mut(position) {
        *bits |= flag;
    }
}

/// A space a line may end at and leave behind.
pub(super) const fn is_breaking_space(character: char) -> bool {
    matches!(character, ' ' | '\t')
}
