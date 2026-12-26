//! [`DomTree`] — the arena aggregate.
//!
//! It owns every node and is the *only* way
//! to mutate the tree; the five invariants of the v0.2 report §2.2 (acyclicity,
//! single parent, no self-parent, an irremovable `Document` root, `Children` ⇄
//! `parent` coherence) are enforced here and nowhere else (`ADR-0010:136`
//! rule 8: no public mutable field).
//!
//! Traversal ([`DomTree::descendants`], [`DomTree::ancestors`]) and
//! serialization ([`crate::serialize_html`]) are read-only and never recurse.

use html::{AttributeName, AttributeValue, Namespace, TagName};

use crate::domain::error::DomError;
use crate::domain::node::{ElementData, NodeData, NodeId, NodeKind, Slot};
use crate::domain::text::{CommentContent, TextContent};
use crate::domain::traversal::{Ancestors, Children, Descendants};

/// A whole document tree: an arena of slots plus the id of the single
/// `Document` root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomTree {
    slots: Vec<Slot>,
    document: NodeId,
    /// The greatest arena index an id is issued for. Lowered by tests only.
    last_id: u32,
}

/// Where in a parent's child list [`DomTree::attach`] places a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attachment {
    End,
    Before(NodeId),
}

impl DomTree {
    /// A fresh tree holding only an empty `Document` root.
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: vec![Slot::Occupied(NodeData::new(NodeKind::Document))],
            document: NodeId::root(),
            last_id: u32::MAX,
        }
    }

    /// The id of the `Document` root — always valid, never removable.
    #[must_use]
    pub const fn document(&self) -> NodeId {
        self.document
    }

    // ---- creation (nodes start detached) -------------------------------

    /// Every `create_*` method fails with [`DomError::ArenaExhausted`] once no
    /// node id is left.
    pub fn create_element(&mut self, tag: TagName) -> Result<NodeId, DomError> {
        self.create_element_ns(tag, Namespace::Html)
    }

    pub fn create_element_ns(
        &mut self,
        tag: TagName,
        namespace: Namespace,
    ) -> Result<NodeId, DomError> {
        self.push_node(NodeData::new(NodeKind::Element(ElementData::new(
            tag, namespace,
        ))))
    }

    pub fn create_text(&mut self, content: TextContent) -> Result<NodeId, DomError> {
        self.push_node(NodeData::new(NodeKind::Text(content)))
    }

    pub fn create_comment(&mut self, content: CommentContent) -> Result<NodeId, DomError> {
        self.push_node(NodeData::new(NodeKind::Comment(content)))
    }

    // ---- structural mutation (invariant-checked) ----------------------

    /// Append `child` as the last child of `parent`, moving it from any current
    /// parent. Enforces invariants 1–3 (report §2.2).
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) -> Result<(), DomError> {
        self.attach(parent, child, Attachment::End)
    }

    /// Insert `new_child` immediately before `anchor` in `parent`'s child list.
    pub fn insert_before(
        &mut self,
        parent: NodeId,
        new_child: NodeId,
        anchor: NodeId,
    ) -> Result<(), DomError> {
        self.attach(parent, new_child, Attachment::Before(anchor))
    }

    /// Unlink `node` from its parent, leaving it detached but still in the arena.
    pub fn detach(&mut self, node: NodeId) -> Result<(), DomError> {
        self.reject_document(node)?;
        self.node(node)?;
        self.detach_from_parent(node)
    }

    /// Unlink `node` and tombstone it together with its whole subtree. Ids into
    /// the removed subtree then resolve to [`DomError::NodeNotFound`].
    pub fn remove(&mut self, node: NodeId) -> Result<(), DomError> {
        self.reject_document(node)?;
        self.detach_from_parent(node)?;
        for doomed in self.collect_subtree(node)? {
            self.tombstone(doomed);
        }
        Ok(())
    }

    /// Replace the content of a `Text` node.
    pub fn set_text(&mut self, node: NodeId, content: TextContent) -> Result<(), DomError> {
        match self.node_mut(node)?.kind_mut() {
            NodeKind::Text(existing) => {
                *existing = content;
                Ok(())
            }
            _ => Err(DomError::NotCharacterData(node)),
        }
    }

    /// Set (or update in place) an attribute on an `Element`.
    pub fn set_attribute(
        &mut self,
        node: NodeId,
        name: AttributeName,
        value: AttributeValue,
    ) -> Result<(), DomError> {
        self.element_mut(node)?.attributes_mut().set(name, value);
        Ok(())
    }

    /// Remove an attribute from an `Element` if present.
    pub fn remove_attribute(&mut self, node: NodeId, name: &AttributeName) -> Result<(), DomError> {
        self.element_mut(node)?.attributes_mut().remove(name);
        Ok(())
    }

    // ---- reads ------------------------------------------------------

    pub fn node_kind(&self, node: NodeId) -> Result<&NodeKind, DomError> {
        self.node(node).map(NodeData::kind)
    }

    pub fn parent(&self, node: NodeId) -> Result<Option<NodeId>, DomError> {
        self.node(node).map(NodeData::parent)
    }

    pub fn first_child(&self, node: NodeId) -> Result<Option<NodeId>, DomError> {
        self.node(node).map(NodeData::first_child)
    }

    pub fn last_child(&self, node: NodeId) -> Result<Option<NodeId>, DomError> {
        self.node(node).map(NodeData::last_child)
    }

    pub fn previous_sibling(&self, node: NodeId) -> Result<Option<NodeId>, DomError> {
        self.node(node).map(NodeData::previous_sibling)
    }

    pub fn next_sibling(&self, node: NodeId) -> Result<Option<NodeId>, DomError> {
        self.node(node).map(NodeData::next_sibling)
    }

    /// Lazy iterator over `parent`'s direct children in document order.
    #[must_use]
    pub fn children(&self, parent: NodeId) -> Children<'_> {
        Children::new(self, parent)
    }

    pub fn tag(&self, node: NodeId) -> Result<&TagName, DomError> {
        match self.node(node)?.kind() {
            NodeKind::Element(element) => Ok(element.tag()),
            _ => Err(DomError::NotAnElement(node)),
        }
    }

    pub fn namespace(&self, node: NodeId) -> Result<Namespace, DomError> {
        match self.node(node)?.kind() {
            NodeKind::Element(element) => Ok(element.namespace()),
            _ => Err(DomError::NotAnElement(node)),
        }
    }

    pub fn is_foreign(&self, node: NodeId) -> Result<bool, DomError> {
        self.namespace(node).map(Namespace::is_foreign)
    }

    pub fn attribute(
        &self,
        node: NodeId,
        name: &AttributeName,
    ) -> Result<Option<&AttributeValue>, DomError> {
        match self.node(node)?.kind() {
            NodeKind::Element(element) => Ok(element.attributes().get(name)),
            _ => Err(DomError::NotAnElement(node)),
        }
    }

    pub fn text(&self, node: NodeId) -> Result<&TextContent, DomError> {
        match self.node(node)?.kind() {
            NodeKind::Text(content) => Ok(content),
            _ => Err(DomError::NotCharacterData(node)),
        }
    }

    /// Pre-order (document-order) iterator over the strict descendants of `root`.
    #[must_use]
    pub fn descendants(&self, root: NodeId) -> Descendants<'_> {
        Descendants::new(self, root)
    }

    /// Iterator from `node`'s parent up to and including the `Document` root.
    #[must_use]
    pub fn ancestors(&self, node: NodeId) -> Ancestors<'_> {
        Ancestors::new(self, node)
    }

    // ---- crate-internal helpers for traversal / serialize ----------

    pub(crate) fn parent_of(&self, node: NodeId) -> Option<NodeId> {
        self.node(node).ok().and_then(NodeData::parent)
    }

    #[cfg(test)]
    pub(crate) const fn set_last_id(&mut self, last_id: u32) {
        self.last_id = last_id;
    }

    // ---- private ------------------------------------------------

    fn push_node(&mut self, data: NodeData) -> Result<NodeId, DomError> {
        let id =
            NodeId::from_index(self.slots.len(), self.last_id).ok_or(DomError::ArenaExhausted)?;
        self.slots.push(Slot::Occupied(data));
        Ok(id)
    }

    fn node(&self, node: NodeId) -> Result<&NodeData, DomError> {
        match self.slots.get(node.index()) {
            Some(Slot::Occupied(data)) => Ok(data),
            _ => Err(DomError::NodeNotFound(node)),
        }
    }

    fn node_mut(&mut self, node: NodeId) -> Result<&mut NodeData, DomError> {
        match self.slots.get_mut(node.index()) {
            Some(Slot::Occupied(data)) => Ok(data),
            _ => Err(DomError::NodeNotFound(node)),
        }
    }

    fn element_mut(&mut self, node: NodeId) -> Result<&mut ElementData, DomError> {
        match self.node_mut(node)?.kind_mut() {
            NodeKind::Element(element) => Ok(element),
            _ => Err(DomError::NotAnElement(node)),
        }
    }

    fn attach(
        &mut self,
        parent: NodeId,
        child: NodeId,
        position: Attachment,
    ) -> Result<(), DomError> {
        Self::reject_self_parent(parent, child)?;
        self.ensure_container(parent)?;
        self.node(child)?;
        self.reject_cycle(parent, child)?;
        self.detach_from_parent(child)?;
        self.place(parent, child, position)?;
        self.node_mut(child)?.set_parent(Some(parent));
        Ok(())
    }

    fn reject_self_parent(parent: NodeId, child: NodeId) -> Result<(), DomError> {
        if parent == child {
            return Err(DomError::SelfParent);
        }
        Ok(())
    }

    fn ensure_container(&self, parent: NodeId) -> Result<(), DomError> {
        match self.node(parent)?.kind() {
            NodeKind::Document | NodeKind::Element(_) => Ok(()),
            _ => Err(DomError::CannotHaveChildren(parent)),
        }
    }

    fn reject_cycle(&self, parent: NodeId, child: NodeId) -> Result<(), DomError> {
        // A childless node is nobody's ancestor, so the O(depth) walk is
        // skipped: appending fresh nodes into a deep chain stays O(1) (#199).
        if self.first_child(child)?.is_none() {
            return Ok(());
        }
        if self.ancestors(parent).any(|ancestor| ancestor == child) {
            return Err(DomError::WouldCycle);
        }
        Ok(())
    }

    fn reject_document(&self, node: NodeId) -> Result<(), DomError> {
        if node == self.document {
            return Err(DomError::CannotDetachDocument);
        }
        Ok(())
    }

    fn detach_from_parent(&mut self, child: NodeId) -> Result<(), DomError> {
        let Some(parent) = self.node(child)?.parent() else {
            return Ok(());
        };
        let prev = self.node(child)?.previous_sibling();
        let next = self.node(child)?.next_sibling();

        if let Some(prev_id) = prev {
            self.node_mut(prev_id)?.set_next_sibling(next);
        } else {
            self.node_mut(parent)?.set_first_child(next);
        }

        if let Some(next_id) = next {
            self.node_mut(next_id)?.set_previous_sibling(prev);
        } else {
            self.node_mut(parent)?.set_last_child(prev);
        }

        let child_data = self.node_mut(child)?;
        child_data.set_parent(None);
        child_data.set_previous_sibling(None);
        child_data.set_next_sibling(None);
        Ok(())
    }

    fn place(
        &mut self,
        parent: NodeId,
        child: NodeId,
        position: Attachment,
    ) -> Result<(), DomError> {
        match position {
            Attachment::End => {
                let old_last = self.node(parent)?.last_child();
                if let Some(last_id) = old_last {
                    self.node_mut(last_id)?.set_next_sibling(Some(child));
                    self.node_mut(child)?.set_previous_sibling(Some(last_id));
                } else {
                    self.node_mut(parent)?.set_first_child(Some(child));
                    self.node_mut(child)?.set_previous_sibling(None);
                }
                self.node_mut(child)?.set_next_sibling(None);
                self.node_mut(parent)?.set_last_child(Some(child));
                Ok(())
            }
            Attachment::Before(anchor) => {
                if self.node(anchor)?.parent() != Some(parent) {
                    return Err(DomError::NodeNotFound(anchor));
                }
                let prev = self.node(anchor)?.previous_sibling();
                self.node_mut(child)?.set_previous_sibling(prev);
                self.node_mut(child)?.set_next_sibling(Some(anchor));
                self.node_mut(anchor)?.set_previous_sibling(Some(child));
                if let Some(prev_id) = prev {
                    self.node_mut(prev_id)?.set_next_sibling(Some(child));
                } else {
                    self.node_mut(parent)?.set_first_child(Some(child));
                }
                Ok(())
            }
        }
    }

    fn collect_subtree(&self, root: NodeId) -> Result<Vec<NodeId>, DomError> {
        self.node(root)?;
        let mut collected = vec![root];
        let mut cursor = 0;
        while cursor < collected.len() {
            let Some(&parent) = collected.get(cursor) else {
                break;
            };
            collected.extend(self.children(parent));
            cursor = cursor.saturating_add(1);
        }
        Ok(collected)
    }

    fn tombstone(&mut self, node: NodeId) {
        if let Some(slot) = self.slots.get_mut(node.index()) {
            *slot = Slot::Tombstone;
        }
    }
}

impl Default for DomTree {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use html::TagName;

    use super::DomTree;
    use crate::domain::error::DomError;
    use crate::domain::node::NodeId;
    use crate::domain::text::{CommentContent, TextContent};

    fn full_tree() -> (DomTree, NodeId) {
        let mut tree = DomTree::new();
        tree.set_last_id(1);
        let last = tree.create_element(TagName::Div).unwrap();
        (tree, last)
    }

    #[test]
    fn every_creation_past_the_last_id_is_refused_and_changes_nothing() {
        let (mut tree, _) = full_tree();
        let before = tree.clone();

        let refused = [
            tree.create_element(TagName::P),
            tree.create_text(TextContent::new("text")),
            tree.create_comment(CommentContent::new("comment")),
        ];

        assert_eq!(refused, [const { Err(DomError::ArenaExhausted) }; 3]);
        assert_eq!(tree, before);
    }

    #[test]
    fn removing_a_node_frees_no_id() {
        let (mut tree, last) = full_tree();
        tree.append_child(tree.document(), last).unwrap();
        tree.remove(last).unwrap();

        assert_eq!(
            tree.create_element(TagName::P),
            Err(DomError::ArenaExhausted)
        );
    }

    #[test]
    fn an_index_past_the_id_space_is_not_saturated_onto_an_id() {
        let past = usize::try_from(u64::from(u32::MAX) + 1).unwrap();

        assert_eq!(NodeId::from_index(past, u32::MAX), None);
    }
}
