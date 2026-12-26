//! The opacity and clip scopes open while painting the flat box list: entering
//! a node opens its ancestors' scopes, leaving a subtree closes them. A loop
//! and an explicit stack, so no nesting depth recurses.

use css::domain::computed::visual::Opacity;
use css::{SnapshotId, StyledNode, StyledTree};
use graphics::{DisplayListBuilder, GraphicsError, PxRect};

/// What one node holds open.
struct Scope<'tree> {
    node: &'tree StyledNode,
    opacity: bool,
    clip: bool,
}

/// The scopes of the node being painted and of its ancestors, outermost first.
pub struct PaintScopes<'tree> {
    styled_tree: &'tree StyledTree,
    open: Vec<Scope<'tree>>,
    is_open: Vec<bool>,
}

impl<'tree> PaintScopes<'tree> {
    pub fn new(styled_tree: &'tree StyledTree) -> Self {
        Self {
            styled_tree,
            open: Vec::new(),
            is_open: vec![false; styled_tree.len()],
        }
    }

    /// Closes what `node` is outside of and opens what it is inside of.
    pub fn enter(
        &mut self,
        node: &'tree StyledNode,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let mut entering = Vec::new();
        let mut ancestor = Some(node);
        while let Some(candidate) = ancestor.filter(|candidate| !self.holds(candidate)) {
            entering.push(candidate);
            ancestor = candidate
                .parent()
                .and_then(|parent| self.styled_tree.node(parent));
        }
        let shared = ancestor.map(StyledNode::node);
        while self
            .open
            .last()
            .is_some_and(|scope| Some(scope.node.node()) != shared)
        {
            self.close_innermost(builder)?;
        }
        for entered in entering.into_iter().rev() {
            self.open_scope(entered, builder)?;
        }
        Ok(())
    }

    /// Cuts everything painted from here to the end of `node`, which is open
    /// and holds no clip inside it yet.
    pub fn clip(
        &mut self,
        node: SnapshotId,
        region: PxRect,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let scope = self
            .open
            .iter_mut()
            .rev()
            .find(|scope| scope.node.node() == node);
        let Some(scope) = scope.filter(|scope| !scope.clip) else {
            return Ok(());
        };
        scope.clip = true;
        builder.push_clip(region)
    }

    pub fn close_all(&mut self, builder: &mut DisplayListBuilder) -> Result<(), GraphicsError> {
        while !self.open.is_empty() {
            self.close_innermost(builder)?;
        }
        Ok(())
    }

    fn holds(&self, node: &StyledNode) -> bool {
        self.is_open
            .get(node.node().index())
            .copied()
            .unwrap_or(false)
    }

    fn open_scope(
        &mut self,
        node: &'tree StyledNode,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        let opacity: Opacity = node.style().visual().opacity();
        if !opacity.is_opaque() {
            builder.push_opacity(opacity.value())?;
        }
        if let Some(open) = self.is_open.get_mut(node.node().index()) {
            *open = true;
        }
        self.open.push(Scope {
            node,
            opacity: !opacity.is_opaque(),
            clip: false,
        });
        Ok(())
    }

    fn close_innermost(&mut self, builder: &mut DisplayListBuilder) -> Result<(), GraphicsError> {
        let Some(scope) = self.open.pop() else {
            return Ok(());
        };
        if let Some(open) = self.is_open.get_mut(scope.node.node().index()) {
            *open = false;
        }
        if scope.clip {
            builder.pop_clip()?;
        }
        if scope.opacity {
            builder.pop_opacity()?;
        }
        Ok(())
    }
}
