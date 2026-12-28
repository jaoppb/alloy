#![allow(clippy::unwrap_used)]

use graphics::Au;
use network::Url;

use super::{ADDRESS_LIMIT, SAVED_BYTES_LIMIT, SavedHistoryError, TITLE_LIMIT};
use crate::domain::history::DocumentKey;
use crate::domain::{
    DocumentTitle, HISTORY_LIMIT, HistoryEntry, SAVED_HISTORIES_LIMIT, SavedHistories,
    ScrollOffset, SessionHistory,
};

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

fn entry(address: &str, title: &str, document: u64) -> HistoryEntry {
    HistoryEntry::new(
        url(address),
        DocumentTitle::collapsed(title),
        DocumentKey::from_number(document),
    )
}

fn history(entries: Vec<HistoryEntry>, shown: usize) -> SessionHistory {
    SessionHistory::restored(entries, shown).unwrap()
}

fn one(history: SessionHistory) -> SavedHistories {
    SavedHistories::new(vec![history], 0).unwrap()
}

fn read(text: &str) -> Result<SavedHistories, SavedHistoryError> {
    SavedHistories::decode(text.as_bytes())
}

#[test]
fn everything_of_every_history_is_read_back() {
    let offset = ScrollOffset::new(Au::from_raw(3), Au::from_raw(4_096));
    let first = history(
        vec![
            entry("http://example.com/a?q=x#\t\ny\\", "A \\ title", 1).scrolled_to(Some(offset)),
            entry("http://example.com/a?q=x#part", "", 1),
            entry("https://example.com:8443/b", "B", 2),
        ],
        1,
    );
    let second = history(vec![entry("http://example.org/", "C", 1)], 0);
    let saved = SavedHistories::new(vec![first, second, SessionHistory::default()], 1);
    let Some(saved) = saved else {
        panic!("three histories fit");
    };

    assert_eq!(read(&saved.encode()), Ok(saved));
}

#[test]
fn documents_are_renumbered_and_stay_shared() {
    let text = "alloy-history 1\nactive 0\nhistory 0\n\
                entry 18446744073709551615 - -\thttp://a.test/\t\n\
                entry 7 - -\thttp://b.test/\t\n\
                entry 18446744073709551615 - -\thttp://a.test/#x\t\nend\n";

    let saved = read(text).unwrap();
    let numbers: Vec<u64> = saved
        .active()
        .unwrap()
        .entries()
        .map(|entry| entry.document().number())
        .collect();

    assert_eq!(numbers, [1, 2, 1]);
}

#[test]
fn a_newer_version_is_told_apart_whatever_follows() {
    for text in ["alloy-history 2\nanything", "alloy-history 99999999999\n"] {
        assert_eq!(read(text), Err(SavedHistoryError::Newer), "{text:?}");
    }
}

#[test]
fn anything_else_is_damaged() {
    let entry = "entry 1 - -\thttp://a.test/\t\n";
    let cases = [
        String::new(),
        "alloy-history 0\n".to_owned(),
        "alloy-history +1\nactive 0\nhistory 0\nend\n".to_owned(),
        "not a history".to_owned(),
        "alloy-history 1\n".to_owned(),
        "alloy-history 1\nactive 0\nend\n".to_owned(),
        "alloy-history 1\nactive 1\nhistory 0\nend\n".to_owned(),
        "alloy-history 1\nactive 0\nhistory 0\n".to_owned(),
        "alloy-history 1\nactive 0\nhistory 0\nend\nmore\n".to_owned(),
        format!("alloy-history 1\nactive 0\n{entry}history 0\nend\n"),
        format!("alloy-history 1\nactive 0\nhistory 1\n{entry}end\n"),
        "alloy-history 1\nactive 0\nhistory 0\nentry 1 - 4\thttp://a.test/\t\nend\n".to_owned(),
        "alloy-history 1\nactive 0\nhistory 0\nentry 1 - -\tnot a url\t\nend\n".to_owned(),
        "alloy-history 1\nactive 0\nhistory 0\nentry 1 - -\thttp://a.test/\t\\q\nend\n".to_owned(),
        "alloy-history 1\nactive 0\nhistory 0\nentry 1 - -\thttp://a.test/\nend\n".to_owned(),
    ];
    for text in cases {
        let outcome = read(&text);
        assert!(
            matches!(outcome, Err(SavedHistoryError::Damaged { .. })),
            "{text:?}: {outcome:?}"
        );
    }
}

#[test]
fn the_counts_and_sizes_are_bounded() {
    let entries = "entry 1 - -\thttp://a.test/\t\n".repeat(HISTORY_LIMIT + 1);
    let many_entries = format!("alloy-history 1\nactive 0\nhistory 0\n{entries}end\n");
    let histories = "history 0\n".repeat(SAVED_HISTORIES_LIMIT + 1);
    let many_histories = format!("alloy-history 1\nactive 0\n{histories}end\n");
    let mut large = b"alloy-history 1\n".to_vec();
    large.resize(SAVED_BYTES_LIMIT + 1, b'x');

    assert!(read(&many_entries).is_err());
    assert!(read(&many_histories).is_err());
    assert_eq!(
        SavedHistories::decode(&large),
        Err(SavedHistoryError::TooLarge)
    );
}

#[test]
fn an_address_too_long_to_read_is_not_written_and_a_long_title_is_cut() {
    let long = format!("http://a.test/{}", "x".repeat(ADDRESS_LIMIT));
    let title = "é".repeat(TITLE_LIMIT);
    let saved = one(history(
        vec![
            entry("http://a.test/first", &title, 1),
            entry(&long, "", 2),
            entry("http://a.test/last", "", 3),
        ],
        1,
    ));

    let read = read(&saved.encode()).unwrap();
    let active = read.active().unwrap();

    assert_eq!(active.entries().len(), 2);
    assert_eq!(active.current_index(), Some(0));
    let kept = active.entry(0).unwrap().title().unwrap().as_str();
    assert_eq!(kept.len(), TITLE_LIMIT);
}

#[test]
fn replacing_the_active_history_keeps_the_others() {
    let other = history(vec![entry("http://other.test/", "", 1)], 0);
    let mut saved = SavedHistories::new(vec![other.clone(), SessionHistory::default()], 1).unwrap();
    let shown = history(vec![entry("http://shown.test/", "", 1)], 0);

    saved.replace_active(shown.clone());

    assert_eq!(saved.histories().collect::<Vec<_>>(), [&other, &shown]);
}
