//! Reading a document's title out of its tree (#84).

use css::{DomSnapshot, NodeRef, SnapshotNodeKind};
use html::TagName;

use crate::application::document_elements;
use crate::domain::DocumentTitle;

/// The collapsed text of the document's first `<title>` in tree order (WHATWG
/// §4.2.2); `None` when there is none or it is blank. An SVG `<title>` or one in
/// a `<template>` does not name the document.
#[must_use]
pub fn document_title(snapshot: &DomSnapshot) -> Option<DocumentTitle> {
    let title = document_elements(snapshot).find(|node| node.tag() == Some(&TagName::Title))?;
    DocumentTitle::collapsed(&child_text(title))
}

/// WHATWG "child text content": the direct text children, concatenated.
fn child_text(parent: NodeRef<'_>) -> String {
    parent
        .children()
        .filter_map(|id| parent.child_node(id))
        .filter(|child| child.kind() == SnapshotNodeKind::Text)
        .filter_map(NodeRef::text)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::document_title;

    fn title_of(markup: &str) -> Option<String> {
        let tree = dom::parse(markup).unwrap().into_tree();
        let snapshot = css::snapshot(&tree, tree.document());
        document_title(&snapshot).map(|title| title.as_str().to_owned())
    }

    #[test]
    fn a_title_in_a_template_does_not_name_the_document() {
        let title = title_of("<template><div><title>inert</title></div></template>");

        assert_eq!(title, None);
    }

    #[test]
    fn a_templated_title_is_passed_over_for_the_next_one() {
        let title = title_of("<template><title>inert</title></template><title>real</title>");

        assert_eq!(title.as_deref(), Some("real"));
    }
}
