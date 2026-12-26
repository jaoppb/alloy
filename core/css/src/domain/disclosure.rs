//! `<details>` (WHATWG HTML §15.5.5, issue #92): what a closed one hides, and
//! the label one without a `<summary>` shows.
//!
//! The spec slots the first `<summary>` child and the rest of the content
//! apart. There are no slots here, so the styled tree takes the box from every
//! other child of a closed `details`, after the cascade, where no author rule
//! can give it back.

use std::collections::BTreeMap;

use html::{Namespace, TagName};

use crate::domain::computed::display::Display;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::{NodeRef, SnapshotId};

/// What the built-in summary of a `<details>` without one reads.
pub const DEFAULT_SUMMARY_LABEL: &str = "Details";

/// One `<details>`: its summary, and whether it is open.
#[derive(Clone, Copy, Debug)]
struct Disclosure {
    summary: Option<SnapshotId>,
    is_open: bool,
}

impl Disclosure {
    fn of(node_ref: NodeRef<'_>) -> Option<Self> {
        if !is_html_element(node_ref, &TagName::Details) {
            return None;
        }
        let summary = node_ref.children().find(|&child| {
            node_ref
                .child_node(child)
                .is_some_and(|child_ref| is_html_element(child_ref, &TagName::Summary))
        });
        Some(Self {
            summary,
            is_open: node_ref.attribute("open").is_some(),
        })
    }

    fn hides(self, child: SnapshotId) -> bool {
        !self.is_open && self.summary != Some(child)
    }
}

fn is_html_element(node_ref: NodeRef<'_>, tag: &TagName) -> bool {
    node_ref.tag() == Some(tag) && node_ref.namespace() == Some(Namespace::Html)
}

/// The `<details>` met so far in a document-order pass. Each one's summary is
/// found once, so a child is answered without rescanning its siblings.
#[derive(Debug, Default)]
pub struct Disclosures {
    by_details: BTreeMap<SnapshotId, Disclosure>,
}

impl Disclosures {
    /// Records `node_ref` if it is a `<details>`.
    pub fn record(&mut self, node_ref: NodeRef<'_>, id: SnapshotId) {
        if let Some(disclosure) = Disclosure::of(node_ref) {
            self.by_details.insert(id, disclosure);
        }
    }

    /// Whether `id` is a recorded `<details>` with no `<summary>` of its own.
    pub fn needs_default_summary(&self, id: SnapshotId) -> bool {
        self.by_details
            .get(&id)
            .is_some_and(|disclosure| disclosure.summary.is_none())
    }

    /// Whether `id` is a recorded `<details>` showing its content.
    pub fn is_open(&self, id: SnapshotId) -> bool {
        self.by_details
            .get(&id)
            .is_some_and(|disclosure| disclosure.is_open)
    }

    /// The `<summary>` child of `id`, if it is a recorded `<details>` with one.
    pub fn summary_of(&self, id: SnapshotId) -> Option<SnapshotId> {
        self.by_details
            .get(&id)
            .and_then(|disclosure| disclosure.summary)
    }

    /// `style`, with no box if a closed parent hides `child`.
    pub fn apply(
        &self,
        style: ComputedStyle,
        parent: Option<SnapshotId>,
        child: SnapshotId,
    ) -> ComputedStyle {
        let is_hidden = parent
            .and_then(|parent_id| self.by_details.get(&parent_id))
            .is_some_and(|disclosure| disclosure.hides(child));
        if !is_hidden {
            return style;
        }
        style.with_display(Display::None)
    }
}
