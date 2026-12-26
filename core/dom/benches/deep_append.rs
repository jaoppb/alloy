//! Criterion benchmark for building a deeply nested tree (#199).
//!
//! Appends a 100k-deep chain one child at a time, as the tree builder does.
//! Report only: no limit is asserted and neither `just gate` nor CI runs it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::missing_docs_in_private_items
)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use dom::DomTree;
use html::TagName;

const DEPTH: usize = 100_000;

fn deep_chain() -> DomTree {
    let mut tree = DomTree::new();
    let mut parent = tree.document();
    for _ in 0..DEPTH {
        let child = tree.create_element(TagName::Div).unwrap();
        tree.append_child(parent, child).expect("append child");
        parent = child;
    }
    tree
}

fn bench_deep_append(c: &mut Criterion) {
    c.bench_function("append_100k_deep_chain", |b| {
        b.iter(|| black_box(deep_chain()));
    });
}

criterion_group!(benches, bench_deep_append);
criterion_main!(benches);
