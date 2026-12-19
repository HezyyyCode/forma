//! The data passed to layout is independent of application callbacks.
use crate::{ActionId, Node};
use std::sync::Arc;

/// Owned application actions, indexed only by the IDs in their declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings<A>(Vec<A>);

impl<A> Bindings<A> {
    /// Look up an action from the same resolved tree.
    pub fn get(&self, id: ActionId) -> Option<&A> {
        self.0.get(id.0)
    }

    /// Consume the table and return actions in ID order.
    pub fn into_vec(self) -> Vec<A> {
        self.0
    }
}

/// A declaration and its action table. Layout sees only the declaration.
///
/// The two are built in a single traversal, including responsive alternatives.
/// A renderer can compare trees even if actions cannot be compared.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Resolved<A> {
    tree: Arc<Node>,
    bindings: Bindings<A>,
}

impl<A> From<Node<A>> for Resolved<A> {
    fn from(root: Node<A>) -> Self {
        Self::bind(root, std::convert::identity)
    }
}

impl<A> Resolved<A> {
    /// Adapt each action as it enters the binding table. The layout tree is
    /// built once, even when a host uses a different callback type.
    pub fn bind<T>(root: Node<T>, mut bind: impl FnMut(T) -> A) -> Self {
        let mut actions = Vec::new();
        let tree = root.map_actions(|action| {
            let id = ActionId(actions.len());
            actions.push(bind(action));
            id
        });
        Self {
            tree: Arc::new(tree),
            bindings: Bindings(actions),
        }
    }

    /// Borrow the owned layout tree whose actions are compact IDs.
    pub fn tree(&self) -> &Node {
        &self.tree
    }
    /// Borrow the table that interprets this tree's action IDs.
    pub fn bindings(&self) -> &Bindings<A> {
        &self.bindings
    }
    /// Sample presentation properties on a private copy when the tree is shared.
    /// Action IDs must continue to refer to this declaration's binding table.
    pub fn tree_mut(&mut self) -> &mut Node {
        Arc::make_mut(&mut self.tree)
    }

    /// Split application actions from a renderable declaration of local slot numbers.
    /// No tree traversal or callback cloning is needed.
    pub fn into_indexed(self) -> (Resolved<usize>, Bindings<A>) {
        let slots = Bindings((0..self.bindings.0.len()).collect());
        (
            Resolved {
                tree: self.tree,
                bindings: slots,
            },
            self.bindings,
        )
    }

    /// Separate the layout tree from the corresponding action table.
    pub fn into_parts(self) -> (Node, Bindings<A>) {
        (Arc::unwrap_or_clone(self.tree), self.bindings)
    }

    /// Share the declaration with a retained renderer or another mount.
    pub fn into_shared_parts(self) -> (Arc<Node>, Bindings<A>) {
        (self.tree, self.bindings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Shortcut;

    #[test]
    fn binding_preserves_action_order_across_children_and_breakpoints() {
        let mut view = Node::stack("page")
            .on_page_shortcut(Shortcut::Up, "page")
            .child(
                Node::new("item")
                    .on_click("click")
                    .on_secondary("menu")
                    .on_drag("drop")
                    .on_shortcut(Shortcut::Left, "left")
                    .at_width(120, Node::new("item").on_click("wide")),
            );
        view.scroll_mut().action = Some("scroll");
        let expected = Resolved::from(view.clone().map_actions(String::from));
        let bound = Resolved::bind(view, String::from);
        assert_eq!(bound, expected);
        assert_eq!(bound.bindings().0.len(), 7);
    }
}
