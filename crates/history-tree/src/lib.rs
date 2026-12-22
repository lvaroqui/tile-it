//! An undo history that never forgets.
//!
//! A linear history drops what was undone as soon as something new is done.
//! [`History`] keeps it instead: the states form a tree, where doing something
//! new after an undo starts a branch next to the one that was undone. Undoing
//! and redoing walk the tree as they would walk a line, and every state ever
//! recorded stays within reach of [`History::go_to`].
//!
//! The history stores whole states rather than the changes between them, so
//! it knows nothing about what the states are: undoing cannot go wrong for
//! lack of knowing how to revert a change. This suits states that are cheap to
//! clone.
//!
//! ```
//! use history_tree::History;
//!
//! let mut history = History::new("a");
//! history.record("ab");
//! history.record("abc");
//!
//! assert_eq!(history.undo(), Some(&"ab"));
//! // Doing something else does not lose "abc": it starts a branch.
//! history.record("abd");
//! assert_eq!(history.len(), 4);
//!
//! // Undo and redo follow the branch last walked.
//! assert_eq!(history.undo(), Some(&"ab"));
//! assert_eq!(history.redo(), Some(&"abd"));
//! ```

/// The states something went through, as a tree rooted at the first one.
///
/// One of the states is the current one. [`record`](Self::record) adds a state
/// after it, [`undo`](Self::undo) and [`redo`](Self::redo) move it up and down
/// the tree.
#[derive(Debug, Clone)]
pub struct History<T> {
    /// The nodes in the order they were recorded, the root first.
    nodes: Vec<Node<T>>,
    current: NodeId,
    saved: Option<NodeId>,
}

/// A state of a [`History`].
///
/// It is only meaningful for the history it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

#[derive(Debug, Clone)]
struct Node<T> {
    state: T,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    /// The child a redo goes to: the last one recorded or walked through.
    redo: Option<NodeId>,
}

impl<T: Default> Default for History<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> History<T> {
    /// A history starting from `initial`, which is never undone.
    pub fn new(initial: T) -> Self {
        let root = Node {
            state: initial,
            parent: None,
            children: Vec::new(),
            redo: None,
        };
        Self {
            nodes: vec![root],
            current: NodeId(0),
            saved: None,
        }
    }

    /// The current state.
    pub fn current(&self) -> &T {
        &self.node(self.current).state
    }

    pub fn current_id(&self) -> NodeId {
        self.current
    }

    /// The state the history started from.
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// The number of states recorded, the first one included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Never true: a history has at least the state it started from.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The state of a node.
    ///
    /// # Panics
    ///
    /// If the node comes from another history and does not exist in this one.
    pub fn state(&self, id: NodeId) -> &T {
        &self.node(id).state
    }

    /// The state a node was recorded after, unless it is the root.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.node(id).parent
    }

    /// The states recorded after a node, oldest first.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.node(id).children
    }

    /// Record a new state after the current one, and make it current.
    ///
    /// A state equal to the current one is not recorded, so that this can be
    /// called whenever the state may have changed.
    ///
    /// Returns the node recorded, if any.
    pub fn record(&mut self, state: T) -> Option<NodeId>
    where
        T: PartialEq,
    {
        if &state == self.current() {
            return None;
        }
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            state,
            parent: Some(self.current),
            children: Vec::new(),
            redo: None,
        });
        let parent = self.node_mut(self.current);
        parent.children.push(id);
        parent.redo = Some(id);
        self.current = id;
        Some(id)
    }

    pub fn can_undo(&self) -> bool {
        self.node(self.current).parent.is_some()
    }

    pub fn can_redo(&self) -> bool {
        self.node(self.current).redo.is_some()
    }

    /// Go back to the state the current one was recorded after.
    ///
    /// Returns the state gone to, or `None` at the root.
    pub fn undo(&mut self) -> Option<&T> {
        let parent = self.node(self.current).parent?;
        // A redo comes back here, whichever branch was last recorded.
        self.node_mut(parent).redo = Some(self.current);
        self.current = parent;
        Some(self.current())
    }

    /// Go forward again, along the branch last recorded or walked through.
    ///
    /// Returns the state gone to, or `None` at the end of the branch.
    pub fn redo(&mut self) -> Option<&T> {
        self.current = self.node(self.current).redo?;
        Some(self.current())
    }

    /// Make any state the current one.
    ///
    /// Redoing from one of the states it was recorded after leads back to it.
    ///
    /// # Panics
    ///
    /// If the node comes from another history and does not exist in this one.
    pub fn go_to(&mut self, id: NodeId) -> &T {
        let mut child = id;
        while let Some(parent) = self.node(child).parent {
            self.node_mut(parent).redo = Some(child);
            child = parent;
        }
        self.current = id;
        self.current()
    }

    /// Remember the current state as the one that is saved.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.current);
    }

    /// Whether the current state is the one last marked as saved.
    pub fn is_saved(&self) -> bool {
        self.saved == Some(self.current)
    }

    fn node(&self, id: NodeId) -> &Node<T> {
        &self.nodes[id.0]
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node<T> {
        &mut self.nodes[id.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a → b → c, with c current.
    fn line() -> History<&'static str> {
        let mut history = History::new("a");
        history.record("b");
        history.record("c");
        history
    }

    #[test]
    fn starts_from_the_initial_state() {
        let history = History::new("a");
        assert_eq!(history.current(), &"a");
        assert_eq!(history.current_id(), history.root());
        assert_eq!(history.len(), 1);
        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn a_recorded_state_becomes_current() {
        let mut history = History::new("a");
        let recorded = history.record("b").expect("the state differs");
        assert_eq!(history.current_id(), recorded);
        assert_eq!(history.current(), &"b");
        assert_eq!(history.parent(recorded), Some(history.root()));
        assert_eq!(history.children(history.root()), &[recorded]);
    }

    #[test]
    fn a_state_equal_to_the_current_one_is_not_recorded() {
        let mut history = line();
        assert_eq!(history.record("c"), None);
        assert_eq!(history.len(), 3);
    }

    #[test]
    fn a_state_equal_to_an_older_one_is_recorded() {
        let mut history = line();
        assert!(history.record("a").is_some());
        assert_eq!(history.len(), 4);
    }

    #[test]
    fn undo_goes_back_up_to_the_root() {
        let mut history = line();
        assert_eq!(history.undo(), Some(&"b"));
        assert_eq!(history.undo(), Some(&"a"));
        assert_eq!(history.undo(), None);
        assert_eq!(history.current(), &"a");
    }

    #[test]
    fn redo_goes_forward_to_the_end_of_the_branch() {
        let mut history = line();
        history.undo();
        history.undo();
        assert_eq!(history.redo(), Some(&"b"));
        assert_eq!(history.redo(), Some(&"c"));
        assert_eq!(history.redo(), None);
        assert_eq!(history.current(), &"c");
    }

    #[test]
    fn recording_after_an_undo_keeps_what_was_undone() {
        let mut history = line();
        let undone = history.current_id();
        history.undo();
        let branch = history.record("d").expect("the state differs");

        assert_eq!(history.len(), 4);
        assert_eq!(history.state(undone), &"c");
        let fork = history.parent(branch).expect("not the root");
        assert_eq!(history.children(fork), &[undone, branch]);
    }

    #[test]
    fn redo_follows_the_branch_last_recorded() {
        let mut history = line();
        history.undo();
        history.record("d");
        history.undo();
        assert_eq!(history.redo(), Some(&"d"));
    }

    #[test]
    fn redo_follows_the_branch_last_walked() {
        let mut history = line();
        let older = history.current_id();
        history.undo();
        history.record("d");

        // Going to the older branch makes it the one to redo along.
        history.go_to(older);
        history.undo();
        assert_eq!(history.redo(), Some(&"c"));
    }

    #[test]
    fn going_to_a_state_sets_the_way_back_to_it_from_the_root() {
        let mut history = line();
        let end = history.current_id();
        history.undo();
        history.record("d");
        history.record("e");

        assert_eq!(history.go_to(end), &"c");
        history.go_to(history.root());
        assert_eq!(history.redo(), Some(&"b"));
        assert_eq!(history.redo(), Some(&"c"));
    }

    #[test]
    fn only_the_state_marked_is_saved() {
        let mut history = line();
        assert!(!history.is_saved());
        history.mark_saved();
        assert!(history.is_saved());

        history.undo();
        assert!(!history.is_saved());
        history.redo();
        assert!(history.is_saved());

        history.record("d");
        assert!(!history.is_saved());
    }
}
