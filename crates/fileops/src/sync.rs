//! Brings the in-memory tree in line with what an operation did on disk.
//!
//! These functions only edit memory. They never rescan or stat the disk, so
//! views update at once and nothing new is read from the filesystem.

use std::ffi::{OsStr, OsString};

use timberstat_filesystem::{EntryKind, FileTree, Metadata, NewEntry, Node, NodeId};

use crate::delete::DeleteReport;
use crate::transfer::TransferReport;

/// Removes every node a delete took off disk from the tree, then refreshes totals.
/// Returns how many nodes left the tree. Nodes that failed stay in the tree.
pub fn apply_delete(tree: &mut FileTree, report: &DeleteReport) -> usize {
    apply_removed(tree, &report.removed)
}

/// Removes source roots that a move took out of their old location.
pub fn apply_moves(tree: &mut FileTree, report: &TransferReport) -> usize {
    apply_removed(tree, &report.moved)
}

/// Renames a node in memory after a successful rename on disk. Descendants' paths follow.
pub fn apply_rename(tree: &mut FileTree, id: NodeId, new_name: &OsStr) -> bool {
    tree.set_name(id, new_name.to_os_string()).is_ok()
}

/// Adds an empty entry under `parent` after a create on disk. Returns its node, or
/// `None` when `parent` is not in the tree.
pub fn apply_create(
    tree: &mut FileTree,
    parent: NodeId,
    name: impl AsRef<OsStr>,
    is_dir: bool,
) -> Option<NodeId> {
    let kind = if is_dir {
        EntryKind::Directory
    } else {
        EntryKind::File
    };
    let entry = NewEntry {
        name: name.as_ref().to_os_string(),
        kind,
        logical_size: 0,
        physical_size: Some(0),
        identity: None,
        hardlink_duplicate: false,
        unreadable: false,
        metadata: Metadata::default(),
    };
    let id = tree.add_child(parent, entry).ok()?;
    tree.roll_up();
    Some(id)
}

/// Adds a copy of `src`'s whole subtree beside it, named `new_name`, after a
/// duplicate on disk. Copies carry no hard-link identity: each is its own file.
/// Returns the new top node, or `None` when `src` has no parent or is missing.
pub fn apply_duplicate(
    tree: &mut FileTree,
    src: NodeId,
    new_name: impl AsRef<OsStr>,
) -> Option<NodeId> {
    let parent = tree.node(src)?.parent()?;
    let top = {
        let node = tree.node(src)?;
        copy_of(node, new_name.as_ref().to_os_string())
    };
    let new_top = tree.add_child(parent, top).ok()?;
    // Explicit stack: a deep folder must not recurse.
    let mut pending = vec![(src, new_top)];
    while let Some((from, to)) = pending.pop() {
        let children: Vec<NodeId> = tree.children(from).collect();
        for child in children {
            let name = tree.node(child)?.name().to_os_string();
            let entry = copy_of(tree.node(child)?, name);
            let new_child = tree.add_child(to, entry).ok()?;
            pending.push((child, new_child));
        }
    }
    tree.roll_up();
    Some(new_top)
}

fn copy_of(node: &Node, name: OsString) -> NewEntry {
    NewEntry {
        name,
        kind: node.kind(),
        logical_size: node.logical_size(),
        physical_size: node.physical_size(),
        identity: None,
        hardlink_duplicate: false,
        unreadable: node.is_unreadable(),
        metadata: node.metadata().clone(),
    }
}

fn apply_removed(tree: &mut FileTree, ids: &[NodeId]) -> usize {
    let mut detached = 0;
    for &id in ids {
        if let Ok(count) = tree.detach(id) {
            detached += count;
        }
    }
    if detached > 0 {
        tree.roll_up();
    }
    detached
}
