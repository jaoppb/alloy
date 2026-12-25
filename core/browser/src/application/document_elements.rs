//! Which elements belong to the document: the one rule shared by the title,
//! the base URL and subresource discovery.

use css::{DomSnapshot, NodeRef};
use html::TagName;

/// The HTML elements of the document, in document order. A foreign (SVG or
/// `MathML`) element is a different element from the HTML one of the same name,
/// and what a `<template>` holds belongs to the template's contents (WHATWG
/// HTML §4.12.3), so neither is yielded. The `<template>` itself is.
pub fn document_elements(snapshot: &DomSnapshot) -> impl Iterator<Item = NodeRef<'_>> {
    let mut contents = TemplateContents::default();
    snapshot
        .nodes_in_document_order()
        .filter_map(|id| snapshot.node(id))
        .filter(move |&node| !contents.record(node))
        .filter(|node| node.tag().is_some() && !node.is_foreign())
}

/// For each node visited so far, by snapshot index, whether its children are
/// template contents. Parents come before their children, so one forward pass
/// answers for any depth without walking ancestors.
#[derive(Default)]
struct TemplateContents(Vec<bool>);

impl TemplateContents {
    /// Records `node`, which must be the next one in document order, and says
    /// whether it is itself inside template contents.
    fn record(&mut self, node: NodeRef<'_>) -> bool {
        let inside = node
            .parent()
            .is_some_and(|parent| self.0.get(parent.index()) == Some(&true));
        self.0.push(inside || is_html_template(node));
        inside
    }
}

fn is_html_template(node: NodeRef<'_>) -> bool {
    node.tag() == Some(&TagName::Template) && !node.is_foreign()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::document_elements;

    fn ids_in_document(markup: &str) -> Vec<String> {
        let tree = dom::parse(markup).unwrap().into_tree();
        let snapshot = css::snapshot(&tree, tree.document());
        document_elements(&snapshot)
            .filter_map(|node| node.attribute("id"))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn template_contents_are_left_out_at_any_depth_and_the_template_is_not() {
        let found = ids_in_document(
            "<body><template id=t><div id=a><template id=u><p id=b></p></template>\
             <p id=c></p></div></template><p id=after></p></body>",
        );

        assert_eq!(found, ["t", "after"]);
    }

    #[test]
    fn foreign_elements_are_left_out() {
        let found = ids_in_document("<body><svg id=s><title id=a></title></svg><p id=p></p>");

        assert_eq!(found, ["p"]);
    }

    #[test]
    fn an_element_named_template_in_svg_hides_nothing() {
        let found = ids_in_document(
            "<body><svg><template><foreignObject><p id=p></p></foreignObject></template></svg>",
        );

        assert_eq!(found, ["p"]);
    }
}
