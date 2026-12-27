//! Moving whole subtrees between trees. Used by subtree refresh (replace a
//! directory's contents with a fresh scan) and multi-root merges (attach one
//! scanned root beneath a synthetic root).
//!
//! Every edit here appends new arena slots and marks removed nodes detached.
//! Arena slots are not reclaimed, same as [`FileTree::detach`].

use super::{FileTree, NewEntry, TreeError};
use crate::node::{EntryKind, Node, NodeId};

impl FileTree {
    /// Attaches a copy of `source`'s root, with everything beneath it, as a new
    /// child of `parent`. Returns the id of the new child. `source` is not changed.
    ///
    /// Ancestors' totals are stale until the next [`roll_up`](FileTree::roll_up).
    pub fn graft(&mut self, parent: NodeId, source: &FileTree) -> Result<NodeId, TreeError> {
        let copied = self.copy_forest(parent, source, &[source.root()])?;
        Ok(copied[0])
    }

    /// Replaces a directory's contents with a copy of `source`.
    ///
    /// The directory keeps its id and name. Its own size, physical size, identity,
    /// flags and metadata come from `source`'s root, and its children are replaced
    /// by `source`'s children. Former children are detached with their subtrees.
    /// Ancestors' totals are stale until the next [`roll_up`](FileTree::roll_up).
    pub fn replace_subtree(&mut self, id: NodeId, source: &FileTree) -> Result<(), TreeError> {
        let node = self
            .node(id)
            .filter(|node| !node.detached)
            .ok_or(TreeError::UnknownNode(id))?;
        if node.kind != EntryKind::Directory {
            return Err(TreeError::NotADirectory(id));
        }
        // Capacity is checked before anything is removed, so a failure leaves the tree intact.
        self.check_capacity(source)?;

        let top = source
            .node(source.root())
            .ok_or(TreeError::UnknownNode(source.root()))?;
        let (logical, physical, identity) = (top.logical_size, top.physical_size, top.identity());
        let (hardlink, unreadable) = (top.hardlink_duplicate, top.unreadable);
        let metadata = top.metadata.clone();

        self.drop_children(id);
        let target = &mut self.nodes[id.index()];
        target.logical_size = logical;
        target.physical_size = physical;
        target.identity = identity;
        target.hardlink_duplicate = hardlink;
        target.unreadable = unreadable;
        target.metadata = metadata;

        let own = super::own_totals(target);
        target.totals = own;
        let children: Vec<NodeId> = source.children(source.root()).collect();
        self.copy_forest(id, source, &children)?;
        self.invalidate_totals();
        Ok(())
    }

    fn check_capacity(&self, source: &FileTree) -> Result<(), TreeError> {
        let needed = self.nodes.len().saturating_add(source.len());
        if NodeId::from_index(needed).is_none() {
            return Err(TreeError::Capacity(self.nodes.len()));
        }
        Ok(())
    }

    /// Detaches every child of `id`, together with their subtrees.
    fn drop_children(&mut self, id: NodeId) {
        let children: Vec<NodeId> = self.children(id).collect();
        for child in children {
            for member in self.subtree_bottom_up(child) {
                self.nodes[member.index()].detached = true;
            }
            let node = &mut self.nodes[child.index()];
            node.parent = None;
            node.next_sibling = None;
        }
        let parent = &mut self.nodes[id.index()];
        parent.first_child = None;
        parent.last_child = None;
        self.invalidate_totals();
    }

    /// Copies the subtrees rooted at `tops` from `source` under `parent`.
    /// Returns the new ids of `tops`, in the same order.
    fn copy_forest(
        &mut self,
        parent: NodeId,
        source: &FileTree,
        tops: &[NodeId],
    ) -> Result<Vec<NodeId>, TreeError> {
        self.check_capacity(source)?;
        let mut members: Vec<NodeId> = tops
            .iter()
            .flat_map(|&top| source.subtree_bottom_up(top))
            .collect();
        // Child ids are greater than their parent's, so ascending order puts parents first.
        members.sort_unstable();

        let mut is_top = vec![false; source.len()];
        for top in tops {
            is_top[top.index()] = true;
        }
        let mut mapped: Vec<Option<NodeId>> = vec![None; source.len()];
        for member in members {
            let node = &source.nodes[member.index()];
            let new_parent = if is_top[member.index()] {
                parent
            } else {
                let source_parent = node.parent.ok_or(TreeError::UnknownNode(member))?;
                mapped[source_parent.index()].ok_or(TreeError::UnknownNode(source_parent))?
            };
            let name = source
                .name(member)
                .ok_or(TreeError::UnknownNode(member))?
                .to_os_string();
            let new_id = self.add_child(new_parent, entry_of(node, name))?;
            mapped[member.index()] = Some(new_id);
        }
        tops.iter()
            .map(|top| mapped[top.index()].ok_or(TreeError::UnknownNode(*top)))
            .collect()
    }
}

fn entry_of(node: &Node, name: std::ffi::OsString) -> NewEntry {
    NewEntry {
        name,
        kind: node.kind,
        logical_size: node.logical_size,
        physical_size: node.physical_size,
        identity: node.identity(),
        hardlink_duplicate: node.hardlink_duplicate,
        unreadable: node.unreadable,
        metadata: node.metadata.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use crate::node::Metadata;

    fn entry(name: &str, kind: EntryKind, size: u64) -> NewEntry {
        NewEntry {
            name: OsString::from(name),
            kind,
            logical_size: size,
            physical_size: Some(size),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
        }
    }

    fn dir(name: &str) -> NewEntry {
        entry(name, EntryKind::Directory, 0)
    }

    #[test]
    fn graft_copies_source_under_parent() {
        let mut source = FileTree::with_root(dir("src"));
        let sub = source.add_child(source.root(), dir("sub")).unwrap();
        source
            .add_child(sub, entry("f.bin", EntryKind::File, 10))
            .unwrap();

        let mut merged = FileTree::with_root(dir("merged"));
        let grafted = merged.graft(merged.root(), &source).unwrap();
        merged.roll_up();

        assert_eq!(merged.name(grafted).unwrap(), "src");
        assert_eq!(merged.node(merged.root()).unwrap().totals().logical, 10);
        assert_eq!(merged.node(grafted).unwrap().totals().files, 1);
        // The source is untouched.
        assert_eq!(source.len(), 3);
    }

    #[test]
    fn grafted_paths_include_the_grafted_root() {
        let mut source = FileTree::with_root(dir("src"));
        let leaf = source
            .add_child(source.root(), entry("a.txt", EntryKind::File, 1))
            .unwrap();
        let mut merged = FileTree::with_root(dir("merged"));
        merged.graft(merged.root(), &source).unwrap();
        let copied_leaf = merged
            .children(NodeId::ROOT)
            .next()
            .and_then(|src| merged.children(src).next());
        let copied_leaf = copied_leaf.expect("copied leaf");
        assert_eq!(
            merged.path_of(copied_leaf).unwrap(),
            std::path::PathBuf::from("merged").join("src").join("a.txt")
        );
        assert_ne!(leaf, copied_leaf);
    }

    #[test]
    fn replace_subtree_swaps_children_and_keeps_the_directory() {
        let mut tree = FileTree::with_root(dir("root"));
        let target = tree.add_child(tree.root(), dir("target")).unwrap();
        let old = tree
            .add_child(target, entry("old.bin", EntryKind::File, 100))
            .unwrap();

        let mut fresh = FileTree::with_root(dir("target"));
        fresh
            .add_child(fresh.root(), entry("new.bin", EntryKind::File, 7))
            .unwrap();
        tree.replace_subtree(target, &fresh).unwrap();
        tree.roll_up();

        assert!(!tree.is_attached(old));
        assert_eq!(tree.name(target).unwrap(), "target");
        assert_eq!(tree.node(tree.root()).unwrap().totals().logical, 7);
        assert_eq!(tree.node(target).unwrap().totals().files, 1);
    }

    #[test]
    fn replace_subtree_rejects_files_and_unknown_nodes() {
        let mut tree = FileTree::with_root(dir("root"));
        let file = tree
            .add_child(tree.root(), entry("f", EntryKind::File, 1))
            .unwrap();
        let fresh = FileTree::with_root(dir("x"));
        assert_eq!(
            tree.replace_subtree(file, &fresh),
            Err(TreeError::NotADirectory(file))
        );
        let bogus = NodeId::from_index(99).unwrap();
        assert_eq!(
            tree.replace_subtree(bogus, &fresh),
            Err(TreeError::UnknownNode(bogus))
        );
    }

    #[test]
    fn replace_subtree_takes_the_fresh_directory_flags() {
        let mut tree = FileTree::with_root(dir("root"));
        let target = tree.add_child(tree.root(), dir("target")).unwrap();
        tree.mark_unreadable(target).unwrap();

        let fresh = FileTree::with_root(dir("target"));
        tree.replace_subtree(target, &fresh).unwrap();
        tree.roll_up();
        assert!(!tree.node(target).unwrap().is_unreadable());
        assert!(tree.node(tree.root()).unwrap().totals().complete);
    }
}
