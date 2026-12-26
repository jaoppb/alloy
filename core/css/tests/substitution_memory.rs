//! Peak memory of a page whose properties all refer to one failed custom
//! property with a very long name in its error (#464). A binary of its own,
//! because the peak is per process.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;

use css::{CascadeResolver, UaCascade, collect_style_sheets, snapshot};

/// Unshared, each of the two pages keeps over 2 GiB.
const PEAK_CEILING_KIBIBYTES: u64 = 100 * 1024;

/// Long enough to matter, within the size a `var()`-bearing value may have.
const NAME_BYTES: usize = 128_000;

const REFERRERS: usize = 20_000;

/// Resolves a page where `--bad` fails on `name` and [`REFERRERS`] custom
/// properties refer to `--bad`.
fn resolve_referrers_of(name: &str) {
    let mut sheet = format!("p {{ --bad: var({name});");
    for referrer in 0..REFERRERS {
        write!(sheet, " --p{referrer}: var(--bad);").unwrap();
    }
    sheet.push_str(" }");

    let mut tree = dom::DomTree::new();
    let root = tree.document();
    let style = tree
        .create_element(html::TagName::new("style").unwrap())
        .unwrap();
    let text = tree.create_text(dom::TextContent::new(&sheet)).unwrap();
    let paragraph = tree
        .create_element(html::TagName::new("p").unwrap())
        .unwrap();
    tree.append_child(root, style).unwrap();
    tree.append_child(style, text).unwrap();
    tree.append_child(root, paragraph).unwrap();

    let dom = snapshot(&tree, root);
    UaCascade::new()
        .resolve(&dom, &collect_style_sheets(&dom))
        .expect("the cascade resolves");
}

/// The process's peak resident set, where the system reports it.
fn peak_kibibytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let peak = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    peak.trim().trim_end_matches("kB").trim().parse().ok()
}

#[test]
fn a_failed_variable_referred_to_often_stays_under_the_memory_ceiling() {
    let long = "z".repeat(NAME_BYTES);
    resolve_referrers_of(&format!("--{long}"));
    resolve_referrers_of(&format!("--z.{long}"));

    let Some(peak) = peak_kibibytes() else {
        return;
    };
    assert!(peak < PEAK_CEILING_KIBIBYTES, "peak was {peak} KiB");
}
