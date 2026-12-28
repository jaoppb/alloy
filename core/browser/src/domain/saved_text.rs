//! The text a [`SavedHistories`] is kept as, version 1 (ADR-0039).
//!
//! ```text
//! alloy-history 1
//! active 0
//! history 1
//! entry 1 0 0<TAB>http://example.com/<TAB>Title
//! entry 2 - -<TAB>http://example.com/next<TAB>
//! end
//! ```
//!
//! `history` carries the index of the entry shown, `entry` the document the
//! entry belongs to and its scroll offset in `Au`. The text is untrusted: every
//! count and length is bounded, and an error names a line, never its content.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::str::SplitTerminator;

use graphics::Au;
use network::Url;

use crate::domain::history::DocumentKey;
use crate::domain::{
    DocumentTitle, HISTORY_LIMIT, HistoryEntry, SAVED_HISTORIES_LIMIT, SavedHistories,
    ScrollOffset, SessionHistory,
};

/// The largest text read. Anything [`encode`](SavedHistories::encode) writes fits.
pub const SAVED_BYTES_LIMIT: usize = 16 * 1024 * 1024;
/// An entry with a longer address is not written.
const ADDRESS_LIMIT: usize = 8 * 1024;
/// A longer title is cut.
const TITLE_LIMIT: usize = 1024;
const MAGIC: &str = "alloy-history ";
const VERSION: u32 = 1;

/// Why a saved history could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SavedHistoryError {
    /// Written by a later version of the format; it is not to be overwritten.
    #[error("the saved history was written by a newer version")]
    Newer,
    #[error("the saved history is damaged at line {line}")]
    Damaged { line: usize },
    #[error("the saved history is larger than {SAVED_BYTES_LIMIT} bytes")]
    TooLarge,
}

impl SavedHistories {
    /// The text of these histories.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut text = format!("{MAGIC}{VERSION}\nactive {}\n", self.active_index());
        for history in self.histories() {
            write_history(&mut text, history);
        }
        text.push_str("end\n");
        text
    }

    /// Reads what [`Self::encode`] wrote.
    ///
    /// # Errors
    ///
    /// [`SavedHistoryError`] when `bytes` are too long, of a newer version or
    /// anything else than version 1.
    pub fn decode(bytes: &[u8]) -> Result<Self, SavedHistoryError> {
        check_version(bytes)?;
        if bytes.len() > SAVED_BYTES_LIMIT {
            return Err(SavedHistoryError::TooLarge);
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| SavedHistoryError::Damaged { line: 1 })?;
        Reader::new(text).read()
    }
}

/// Looks only at the first line, so a newer file is known whatever follows it.
fn check_version(bytes: &[u8]) -> Result<(), SavedHistoryError> {
    let damaged = SavedHistoryError::Damaged { line: 1 };
    let first = bytes
        .split(|byte| *byte == b'\n')
        .next()
        .unwrap_or_default();
    let version = std::str::from_utf8(first)
        .ok()
        .and_then(|line| line.strip_prefix(MAGIC))
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or(damaged)?;
    match version.parse::<u32>() {
        Ok(VERSION) => Ok(()),
        Ok(0) => Err(damaged),
        _ => Err(SavedHistoryError::Newer),
    }
}

fn write_history(text: &mut String, history: &SessionHistory) {
    let kept: Vec<(usize, &HistoryEntry)> = history
        .entries()
        .enumerate()
        .filter(|(_, entry)| entry.address().to_string().len() <= ADDRESS_LIMIT)
        .collect();
    let shown = history.current_index().unwrap_or_default();
    let up_to_shown = kept.iter().filter(|(index, _)| *index <= shown).count();
    let _ = writeln!(text, "history {}", up_to_shown.saturating_sub(1));
    for (_, entry) in kept {
        write_entry(text, entry);
    }
}

fn write_entry(text: &mut String, entry: &HistoryEntry) {
    let offset = entry.offset().map_or_else(
        || "- -".to_owned(),
        |offset| format!("{} {}", offset.x().raw(), offset.y().raw()),
    );
    let title = entry.title().map(DocumentTitle::as_str).unwrap_or_default();
    let _ = writeln!(
        text,
        "entry {} {offset}\t{}\t{}",
        entry.document().number(),
        escaped(&entry.address().to_string()),
        escaped(cut(title, TITLE_LIMIT)),
    );
}

fn cut(text: &str, limit: usize) -> &str {
    let end = (0..=limit.min(text.len()))
        .rev()
        .find(|end| text.is_char_boundary(*end))
        .unwrap_or_default();
    text.get(..end).unwrap_or_default()
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescaped(text: &str) -> Option<String> {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        plain.push(match characters.next()? {
            '\\' => '\\',
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            _ => return None,
        });
    }
    Some(plain)
}

/// The lines after the version, and the number of the one last read.
struct Reader<'a> {
    lines: SplitTerminator<'a, char>,
    line: usize,
}

/// The entries of one history as they are read.
#[derive(Default)]
struct Pending {
    shown: usize,
    entries: Vec<HistoryEntry>,
    /// The file's document numbers, renumbered from 1.
    documents: HashMap<u64, u64>,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        // Not `str::lines`: a `\r` is content, escaped or damage, never a line end.
        let mut lines = text.split_terminator('\n');
        let _version = lines.next();
        Self { lines, line: 1 }
    }

    const fn damaged(&self) -> SavedHistoryError {
        SavedHistoryError::Damaged { line: self.line }
    }

    fn next_line(&mut self) -> Result<&'a str, SavedHistoryError> {
        self.line = self.line.saturating_add(1);
        self.lines.next().ok_or_else(|| self.damaged())
    }

    fn read(mut self) -> Result<SavedHistories, SavedHistoryError> {
        let first = self.next_line()?;
        let active = first
            .strip_prefix("active ")
            .and_then(|index| index.parse::<usize>().ok())
            .ok_or_else(|| self.damaged())?;
        let mut histories = Vec::new();
        let mut pending: Option<Pending> = None;
        loop {
            let line = self.next_line()?;
            if let Some(entry) = line.strip_prefix("entry ") {
                self.add(pending.as_mut(), entry)?;
                continue;
            }
            if let Some(previous) = pending.take() {
                histories.push(self.finish(previous)?);
            }
            if line == "end" {
                break;
            }
            pending = Some(self.start(line, histories.len())?);
        }
        if self.lines.next().is_some() {
            return Err(self.damaged());
        }
        SavedHistories::new(histories, active).ok_or_else(|| self.damaged())
    }

    fn start(&self, line: &str, already: usize) -> Result<Pending, SavedHistoryError> {
        let shown = line
            .strip_prefix("history ")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|_| already < SAVED_HISTORIES_LIMIT)
            .ok_or_else(|| self.damaged())?;
        Ok(Pending {
            shown,
            ..Pending::default()
        })
    }

    fn add(&self, pending: Option<&mut Pending>, line: &str) -> Result<(), SavedHistoryError> {
        let pending = pending
            .filter(|pending| pending.entries.len() < HISTORY_LIMIT)
            .ok_or_else(|| self.damaged())?;
        let entry = entry_of(line, &mut pending.documents).ok_or_else(|| self.damaged())?;
        pending.entries.push(entry);
        Ok(())
    }

    fn finish(&self, pending: Pending) -> Result<SessionHistory, SavedHistoryError> {
        SessionHistory::restored(pending.entries, pending.shown).ok_or_else(|| self.damaged())
    }
}

fn entry_of(line: &str, documents: &mut HashMap<u64, u64>) -> Option<HistoryEntry> {
    let mut fields = line.split('\t');
    let (numbers, address, title) = (fields.next()?, fields.next()?, fields.next()?);
    if fields.next().is_some() {
        return None;
    }
    let mut numbers = numbers.split(' ');
    let document = numbers.next()?.parse::<u64>().ok()?;
    let offset = offset_of(numbers.next()?, numbers.next()?)?;
    let address = unescaped(address).filter(|address| address.len() <= ADDRESS_LIMIT)?;
    let title = unescaped(title).filter(|title| title.len() <= TITLE_LIMIT)?;
    let next = u64::try_from(documents.len()).ok()?.saturating_add(1);
    let document = DocumentKey::from_number(*documents.entry(document).or_insert(next));
    let entry = HistoryEntry::new(
        Url::parse(&address).ok()?,
        DocumentTitle::collapsed(&title),
        document,
    );
    Some(entry.scrolled_to(offset))
}

/// `Some(None)` for an entry saved without an offset.
#[allow(clippy::option_option)]
fn offset_of(x: &str, y: &str) -> Option<Option<ScrollOffset>> {
    if (x, y) == ("-", "-") {
        return Some(None);
    }
    let x = Au::from_raw(x.parse().ok()?);
    let y = Au::from_raw(y.parse().ok()?);
    Some(Some(ScrollOffset::new(x, y)))
}

#[cfg(test)]
#[path = "saved_text_tests.rs"]
mod tests;
