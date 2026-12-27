use std::{ffi::OsString, path::PathBuf};

use crate::{
    arena::NodeArena,
    names::{NameArena, NameRef},
    node::{EntryKind, FileIdentity, Metadata, Node, NodeId, Totals},
    provenance::ScanProvenance,
};

mod graft;

/// Errors from structural tree edits.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TreeError {
    #[error("node {0:?} does not exist")]
    UnknownNode(NodeId),
    #[error("node {0:?} is not a directory and cannot have children")]
    NotADirectory(NodeId),
    #[error("tree would exceed {0} nodes, the limit of the NodeId range")]
    Capacity(usize),
    #[error("the root directory cannot be detached")]
    RootCannotBeDetached,
    #[error("moving node {0:?} would make it its own ancestor")]
    WouldCycle(NodeId),
}

/// Data for one entry being added to the tree.
#[derive(Debug, Clone)]
pub struct NewEntry {
    pub name: OsString,
    pub kind: EntryKind,
    pub logical_size: u64,
    pub physical_size: Option<u64>,
    pub identity: Option<FileIdentity>,
    pub hardlink_duplicate: bool,
    pub unreadable: bool,
    pub metadata: Metadata,
}

impl NewEntry {
    /// A directory entry with no size of its own.
    pub fn directory(name: OsString, metadata: Metadata) -> Self {
        Self {
            name,
            kind: EntryKind::Directory,
            logical_size: 0,
            physical_size: None,
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata,
        }
    }
}

/// Arena-backed filesystem tree.
///
/// Nodes live in a chunked append-only arena and refer to each other by [`NodeId`],
/// so a multi-million-entry tree needs no per-node heap allocation beyond its name.
#[derive(Debug, Clone)]
pub struct FileTree {
    nodes: NodeArena,
    names: NameArena,
    rolled_up: bool,
    /// Set when a roll-up has to rebuild each node's totals from its own fields. Fresh
    /// nodes start with their own totals, so a scan's first roll-up skips that pass.
    totals_reset_needed: bool,
    /// Set when a node moved under a parent with a larger id, breaking the
    /// children-after-parent order the fast reverse roll-up relies on.
    order_violated: bool,
    provenance: Option<ScanProvenance>,
}

impl FileTree {
    /// Creates a tree whose root is the given directory.
    ///
    /// Synthetic trees start without provenance. Scanners attach it before returning a result.
    pub fn with_root(mut root: NewEntry) -> Self {
        let mut names = NameArena::default();
        let name = names.push(std::mem::take(&mut root.name));
        let node = make_node(None, root, name);
        Self {
            nodes: NodeArena::new(node),
            names,
            rolled_up: false,
            totals_reset_needed: false,
            order_violated: false,
            provenance: None,
        }
    }

    /// How this tree was produced, or `None` for a synthetic tree.
    pub fn provenance(&self) -> Option<&ScanProvenance> {
        self.provenance.as_ref()
    }

    /// Records how this tree was produced.
    pub fn set_provenance(&mut self, provenance: ScanProvenance) {
        self.provenance = Some(provenance);
    }

    pub const fn root(&self) -> NodeId {
        NodeId::ROOT
    }

    /// Number of nodes, including the root.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index())
    }

    /// Name of the node with `id`, or `None` when it does not exist.
    pub fn name(&self, id: NodeId) -> Option<&std::ffi::OsStr> {
        let node = self.nodes.get(id.index())?;
        Some(self.names.get(node.name))
    }

    /// Appends a child to a directory and returns its id.
    pub fn add_child(&mut self, parent: NodeId, mut entry: NewEntry) -> Result<NodeId, TreeError> {
        let parent_index = parent.index();
        let parent_node = self
            .nodes
            .get(parent_index)
            .ok_or(TreeError::UnknownNode(parent))?;
        if parent_node.kind != EntryKind::Directory {
            return Err(TreeError::NotADirectory(parent));
        }

        let id =
            NodeId::from_index(self.nodes.len()).ok_or(TreeError::Capacity(self.nodes.len()))?;
        let name = self.names.push(std::mem::take(&mut entry.name));
        self.nodes.link_child(parent_index, id);
        self.nodes.push(make_node(Some(parent), entry, name));
        self.invalidate_totals();
        Ok(id)
    }

    /// Marks a directory whose contents could not be fully read.
    /// Its ancestors' totals become incomplete on the next [`roll_up`](Self::roll_up).
    pub fn mark_unreadable(&mut self, id: NodeId) -> Result<(), TreeError> {
        let node = self
            .nodes
            .get_mut(id.index())
            .ok_or(TreeError::UnknownNode(id))?;
        node.unreadable = true;
        node.totals.complete = false;
        if self.rolled_up {
            self.totals_reset_needed = true;
        }
        self.rolled_up = false;
        Ok(())
    }

    /// Marks totals stale. If a roll-up has ever been summed into the nodes, the next
    /// roll-up must first rebuild each node's own totals before adding children.
    pub(super) fn invalidate_totals(&mut self) {
        if self.rolled_up {
            self.totals_reset_needed = true;
        }
        self.rolled_up = false;
    }

    /// True when the node is still part of the tree (not removed by [`detach`](Self::detach)).
    pub fn is_attached(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|node| !node.detached)
    }

    /// Ids of every attached node, in arena order (parents before their children).
    pub fn attached_ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| !node.detached)
            .filter_map(|(index, _)| NodeId::from_index(index))
    }

    /// The node and every node beneath it, children before their parent.
    ///
    /// A child's id is always greater than its parent's, so sorting by descending
    /// id gives the bottom-up order that file deletion needs.
    pub fn subtree_bottom_up(&self, id: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![id];
        while let Some(current) = stack.pop() {
            found.push(current);
            stack.extend(self.children(current));
        }
        found.sort_unstable_by(|a, b| b.cmp(a));
        found
    }

    /// Removes a node and its subtree from the tree structure. Returns how many
    /// nodes were detached (zero when it was already detached).
    ///
    /// Ancestors' totals are stale until the next [`roll_up`](Self::roll_up).
    /// Arena slots are not reclaimed, so repeated edits grow memory slightly.
    pub fn detach(&mut self, id: NodeId) -> Result<usize, TreeError> {
        let node = self.node(id).ok_or(TreeError::UnknownNode(id))?;
        if node.detached {
            return Ok(0);
        }
        let Some(parent) = node.parent else {
            return Err(TreeError::RootCannotBeDetached);
        };
        let subtree = self.subtree_bottom_up(id);
        for member in &subtree {
            self.nodes[member.index()].detached = true;
        }
        self.nodes.unlink_child(parent.index(), id);
        self.nodes[id.index()].parent = None;
        self.invalidate_totals();
        Ok(subtree.len())
    }

    /// Changes a node's name. Paths of its descendants follow automatically.
    pub fn set_name(&mut self, id: NodeId, name: OsString) -> Result<(), TreeError> {
        let name_ref = self.names.push(name);
        let node = self
            .nodes
            .get_mut(id.index())
            .ok_or(TreeError::UnknownNode(id))?;
        node.name = name_ref;
        Ok(())
    }

    /// Moves an attached node under another directory, optionally renaming it. The subtree
    /// moves with it.
    pub fn move_node(
        &mut self,
        id: NodeId,
        new_parent: NodeId,
        name: OsString,
    ) -> Result<(), TreeError> {
        if id == self.root() {
            return Err(TreeError::RootCannotBeDetached);
        }
        let node = self.node(id).ok_or(TreeError::UnknownNode(id))?;
        if node.detached {
            return Err(TreeError::UnknownNode(id));
        }
        let parent = self
            .node(new_parent)
            .ok_or(TreeError::UnknownNode(new_parent))?;
        if parent.detached {
            return Err(TreeError::UnknownNode(new_parent));
        }
        if parent.kind != EntryKind::Directory {
            return Err(TreeError::NotADirectory(new_parent));
        }
        let mut walk = Some(new_parent);
        while let Some(current) = walk {
            if current == id {
                return Err(TreeError::WouldCycle(id));
            }
            walk = self.node(current).and_then(|n| n.parent);
        }
        if let Some(old_parent) = node.parent {
            self.nodes.unlink_child(old_parent.index(), id);
        }
        let name_ref = self.names.push(name);
        self.nodes.link_child(new_parent.index(), id);
        let node = &mut self.nodes[id.index()];
        node.parent = Some(new_parent);
        node.name = name_ref;
        if new_parent.index() > id.index() {
            self.order_violated = true;
        }
        self.invalidate_totals();
        Ok(())
    }

    /// Replaces a node's own sizes, metadata and unreadable flag after a file changed.
    pub fn update_node(
        &mut self,
        id: NodeId,
        logical_size: u64,
        physical_size: Option<u64>,
        metadata: Metadata,
        unreadable: bool,
    ) -> Result<(), TreeError> {
        let node = self
            .nodes
            .get_mut(id.index())
            .ok_or(TreeError::UnknownNode(id))?;
        if node.detached {
            return Err(TreeError::UnknownNode(id));
        }
        node.logical_size = logical_size;
        node.physical_size = physical_size;
        node.metadata = metadata;
        node.unreadable = unreadable;
        node.hardlink_duplicate = false;
        self.invalidate_totals();
        Ok(())
    }

    /// Iterates the direct children of a node in insertion order.
    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children {
            tree: self,
            next: self.node(id).and_then(|node| node.first_child),
        }
    }

    /// Recomputes every node's subtree totals. Idempotent; cheap when nothing changed.
    ///
    /// Runs with no recursion, so depth is unbounded. A fresh tree already has each node's
    /// own totals, so the first roll-up skips the reset pass; only a tree that was summed
    /// before needs it.
    pub fn roll_up(&mut self) {
        if self.rolled_up {
            return;
        }
        if self.totals_reset_needed {
            for node in self.nodes.iter_mut() {
                node.totals = own_totals(node);
            }
        }
        if self.order_violated {
            // A moved subtree can sit under a newer parent, so use an explicit post-order
            // walk over attached nodes instead of the fast reverse pass.
            let mut stack = vec![(self.root(), false)];
            while let Some((id, exited)) = stack.pop() {
                if exited {
                    let Some(child) = self.nodes.get(id.index()).map(|node| node.totals) else {
                        continue;
                    };
                    let Some(parent) = self.nodes.get(id.index()).and_then(|node| node.parent)
                    else {
                        continue;
                    };
                    if let Some(parent_node) = self.nodes.get_mut(parent.index()) {
                        add_totals(&mut parent_node.totals, child);
                    }
                } else {
                    stack.push((id, true));
                    for child in self.children(id) {
                        stack.push((child, false));
                    }
                }
            }
        } else {
            // Children always have larger ids than their parent, so walking backwards
            // finishes every child before its contribution is added to the parent.
            for index in (1..self.nodes.len()).rev() {
                let child = self.nodes[index].totals;
                let Some(parent) = self.nodes[index].parent else {
                    continue;
                };
                if let Some(parent_node) = self.nodes.get_mut(parent.index()) {
                    add_totals(&mut parent_node.totals, child);
                }
            }
        }
        self.rolled_up = true;
        self.totals_reset_needed = false;
    }

    /// Full path of a node relative to the root's own name, e.g. `root\a\b.txt`.
    /// Components are joined with the platform separator. The root's name is the first component.
    pub fn path_of(&self, id: NodeId) -> Option<PathBuf> {
        let mut components = Vec::new();
        let mut current = Some(id);
        while let Some(node_id) = current {
            let node = self.node(node_id)?;
            components.push(self.name(node_id)?.to_os_string());
            current = node.parent;
        }
        let mut path = PathBuf::new();
        for component in components.iter().rev() {
            path.push(component);
        }
        Some(path)
    }
}

fn add_totals(parent: &mut Totals, child: Totals) {
    parent.logical = parent.logical.saturating_add(child.logical);
    parent.physical = parent.physical.saturating_add(child.physical);
    parent.physical_known &= child.physical_known;
    parent.files = parent.files.saturating_add(child.files);
    parent.directories = parent.directories.saturating_add(child.directories);
    parent.complete &= child.complete;
}

fn make_node(parent: Option<NodeId>, entry: NewEntry, name: NameRef) -> Node {
    let totals = Totals {
        logical: entry.logical_size,
        physical: entry.physical_size.unwrap_or(0),
        physical_known: entry.physical_size.is_some(),
        files: u64::from(entry.kind == EntryKind::File),
        directories: u64::from(entry.kind == EntryKind::Directory),
        complete: !entry.unreadable,
    };
    Node {
        name,
        parent,
        first_child: None,
        last_child: None,
        next_sibling: None,
        kind: entry.kind,
        logical_size: entry.logical_size,
        physical_size: entry.physical_size,
        identity: entry.identity,
        hardlink_duplicate: entry.hardlink_duplicate,
        unreadable: entry.unreadable,
        metadata: entry.metadata,
        totals,
        detached: false,
    }
}

/// A node's own contribution to totals, before its children are added in.
pub(super) fn own_totals(node: &Node) -> Totals {
    Totals {
        logical: node.logical_size,
        physical: node.physical_size.unwrap_or(0),
        physical_known: node.physical_size.is_some(),
        files: u64::from(node.kind == EntryKind::File),
        directories: u64::from(node.kind == EntryKind::Directory),
        complete: !node.unreadable,
    }
}

/// Iterator over the direct children of one node.
pub struct Children<'a> {
    tree: &'a FileTree,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let current = self.next?;
        self.next = self.tree.node(current)?.next_sibling;
        Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn file(name: &str, size: u64, physical: Option<u64>) -> NewEntry {
        NewEntry {
            name: OsString::from(name),
            kind: EntryKind::File,
            logical_size: size,
            physical_size: physical,
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
        }
    }

    fn dir(name: &str) -> NewEntry {
        // Unix scans always report a directory's own physical size (st_blocks).
        // Mirror that so `physical_known` reflects the files under test.
        let mut entry = NewEntry::directory(OsString::from(name), Metadata::default());
        entry.physical_size = Some(0);
        entry
    }

    fn new_tree() -> FileTree {
        FileTree::with_root(dir("root"))
    }

    /// A scan keeps one node per entry, so on millions of files each byte here counts.
    /// The identity sits inline (24 bytes) instead of behind a pointer, which costs a
    /// word of padding but saves one heap allocation for every file.
    #[test]
    fn a_node_stays_small() {
        assert_eq!(size_of::<Option<NodeId>>(), size_of::<NodeId>());
        assert!(size_of::<Node>() <= 176, "{}", size_of::<Node>());
    }

    #[test]
    fn node_ids_round_trip_and_stop_at_the_limit() {
        assert_eq!(NodeId::ROOT.index(), 0);
        assert_eq!(NodeId::from_index(7).unwrap().index(), 7);
        assert!(NodeId::from_index(u32::MAX as usize).is_none());
    }

    #[test]
    fn root_is_node_zero_and_a_directory() {
        let tree = new_tree();
        assert_eq!(tree.root(), NodeId::ROOT);
        assert_eq!(tree.node(tree.root()).unwrap().kind(), EntryKind::Directory);
        assert_eq!(tree.len(), 1);
    }

    #[test]
    fn children_keep_insertion_order() {
        let mut tree = new_tree();
        let a = tree.add_child(NodeId::ROOT, file("a", 1, Some(1))).unwrap();
        let b = tree.add_child(NodeId::ROOT, dir("b")).unwrap();
        let c = tree.add_child(NodeId::ROOT, file("c", 1, Some(1))).unwrap();
        let order: Vec<NodeId> = tree.children(NodeId::ROOT).collect();
        assert_eq!(order, vec![a, b, c]);
    }

    #[test]
    fn child_ids_are_greater_than_parent_id() {
        let mut tree = new_tree();
        let d = tree.add_child(NodeId::ROOT, dir("d")).unwrap();
        let f = tree.add_child(d, file("f", 1, Some(1))).unwrap();
        assert!(f > d && d > NodeId::ROOT);
    }

    #[test]
    fn adding_under_a_file_is_rejected() {
        let mut tree = new_tree();
        let f = tree.add_child(NodeId::ROOT, file("f", 1, Some(1))).unwrap();
        assert_eq!(
            tree.add_child(f, file("x", 1, Some(1))),
            Err(TreeError::NotADirectory(f))
        );
    }

    #[test]
    fn unknown_parent_is_rejected() {
        let mut tree = new_tree();
        let bogus = NodeId::from_index(99).unwrap();
        assert_eq!(
            tree.add_child(bogus, file("x", 1, Some(1))),
            Err(TreeError::UnknownNode(bogus))
        );
    }

    #[test]
    fn rollup_sums_children_and_counts_entries() {
        let mut tree = new_tree();
        let sub = tree.add_child(NodeId::ROOT, dir("sub")).unwrap();
        tree.add_child(NodeId::ROOT, file("a", 10, Some(4096)))
            .unwrap();
        tree.add_child(sub, file("b", 200, Some(4096))).unwrap();
        tree.add_child(sub, file("c", 0, Some(0))).unwrap();
        tree.roll_up();

        let root = tree.node(NodeId::ROOT).unwrap().totals();
        assert_eq!(root.logical, 210);
        assert_eq!(root.physical, 8192);
        assert_eq!(root.files, 3);
        assert_eq!(root.directories, 2, "root plus one subdirectory");
        assert!(root.physical_known && root.complete);

        let sub_totals = tree.node(sub).unwrap().totals();
        assert_eq!(sub_totals.logical, 200);
        assert_eq!(sub_totals.files, 2);
        assert_eq!(sub_totals.directories, 1);
    }

    #[test]
    fn unknown_physical_size_makes_subtree_physical_unknown() {
        let mut tree = new_tree();
        tree.add_child(NodeId::ROOT, file("a", 10, Some(4096)))
            .unwrap();
        tree.add_child(NodeId::ROOT, file("b", 10, None)).unwrap();
        tree.roll_up();
        let root = tree.node(NodeId::ROOT).unwrap().totals();
        assert!(!root.physical_known);
        assert_eq!(root.logical, 20, "logical is still fully known");
    }

    #[test]
    fn unreadable_directory_makes_ancestors_incomplete() {
        let mut tree = new_tree();
        let sub = tree.add_child(NodeId::ROOT, dir("sub")).unwrap();
        tree.mark_unreadable(sub).unwrap();
        tree.roll_up();
        assert!(!tree.node(NodeId::ROOT).unwrap().totals().complete);
        assert!(!tree.node(sub).unwrap().totals().complete);
    }

    #[test]
    fn rollup_is_idempotent_and_refreshes_after_edits() {
        let mut tree = new_tree();
        tree.add_child(NodeId::ROOT, file("a", 5, Some(5))).unwrap();
        tree.roll_up();
        tree.roll_up();
        assert_eq!(tree.node(NodeId::ROOT).unwrap().totals().logical, 5);
        tree.add_child(NodeId::ROOT, file("b", 7, Some(7))).unwrap();
        tree.roll_up();
        assert_eq!(tree.node(NodeId::ROOT).unwrap().totals().logical, 12);
    }

    #[test]
    fn deep_chain_rolls_up_without_recursion() {
        let mut tree = new_tree();
        let mut parent = NodeId::ROOT;
        for depth in 0..10_000 {
            parent = tree.add_child(parent, dir(&format!("d{depth}"))).unwrap();
        }
        tree.add_child(parent, file("leaf", 42, Some(42))).unwrap();
        tree.roll_up();
        assert_eq!(tree.node(NodeId::ROOT).unwrap().totals().logical, 42);
        assert_eq!(
            tree.node(NodeId::ROOT).unwrap().totals().directories,
            10_001
        );
    }

    #[test]
    fn path_of_joins_names_from_root() {
        let mut tree = FileTree::with_root(dir("root"));
        let sub = tree.add_child(NodeId::ROOT, dir("sub")).unwrap();
        let leaf = tree
            .add_child(sub, file("naïve 日本.txt", 1, Some(1)))
            .unwrap();
        let path = tree.path_of(leaf).unwrap();
        assert_eq!(
            path,
            PathBuf::from("root").join("sub").join("naïve 日本.txt")
        );
        assert_eq!(tree.name(leaf).unwrap(), OsStr::new("naïve 日本.txt"));
    }
}
