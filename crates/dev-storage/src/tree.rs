//! Read-only marker lookups over the scanner's in-memory tree. Paths are not stored: the
//! analysis carries each folder's path down its own walk, and builds a path for any other
//! node only when a report item or issue needs one.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use timberstat_filesystem::{EntryKind, FileTree, Node, NodeId};

use crate::patterns;

pub(crate) struct TreeIndex<'a> {
    tree: &'a FileTree,
    scan_root: &'a Path,
}

impl<'a> TreeIndex<'a> {
    pub fn new(tree: &'a FileTree, scan_root: &'a Path) -> Self {
        Self { tree, scan_root }
    }

    pub fn root(&self) -> NodeId {
        self.tree.root()
    }

    pub fn scan_root(&self) -> &Path {
        self.scan_root
    }

    pub fn node(&self, id: NodeId) -> &Node {
        self.tree.node(id).expect("indexed node must exist")
    }

    /// The node's name; empty for a missing node.
    pub fn name(&self, id: NodeId) -> &OsStr {
        self.tree.name(id).unwrap_or(OsStr::new(""))
    }

    /// The node's path under the scan root, built by walking up to the root. For the rare nodes
    /// a walk did not already hold a path for (unreadable entries inside a claimed folder).
    pub fn path_of(&self, id: NodeId) -> PathBuf {
        let mut names: Vec<&OsStr> = Vec::new();
        let mut current = id;
        while current != self.tree.root() {
            let node = self.node(current);
            names.push(self.name(current));
            let Some(parent) = node.parent() else { break };
            current = parent;
        }
        let mut path = self.scan_root.to_path_buf();
        path.extend(names.iter().rev());
        path
    }

    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.children(id)
    }

    pub fn has_marker(&self, id: NodeId, marker: &str) -> bool {
        self.children(id)
            .any(|child| name_eq(self.name(child), OsStr::new(marker)))
    }

    pub fn has_file_marker(&self, id: NodeId, marker: &str) -> bool {
        self.children(id).any(|child| {
            self.node(child).kind() == EntryKind::File
                && name_eq(self.name(child), OsStr::new(marker))
        })
    }

    pub fn has_visual_studio_project(&self, id: NodeId) -> bool {
        self.children(id).any(|child| {
            self.node(child).kind() == EntryKind::File
                && patterns::has_visual_studio_project_extension(self.name(child))
        })
    }

    pub fn has_visual_studio_context(&self, id: NodeId) -> bool {
        if patterns::name_is(self.name(id), ".vs") {
            return true;
        }
        let Some(parent) = self.node(id).parent() else {
            return false;
        };
        if self.has_visual_studio_project(parent) {
            return true;
        }
        self.node(parent)
            .parent()
            .is_some_and(|grandparent| self.has_visual_studio_project(grandparent))
    }

    /// True when any file under `id` is a Rust artifact. Stops at the first one found.
    pub fn contains_rust_artifact(&self, id: NodeId) -> bool {
        let mut pending = vec![id];
        while let Some(parent) = pending.pop() {
            for child in self.children(parent) {
                let node = self.node(child);
                match node.kind() {
                    EntryKind::File if patterns::is_rust_artifact(self.name(child)) => return true,
                    EntryKind::Directory => pending.push(child),
                    _ => {}
                }
            }
        }
        false
    }

    /// Every unreadable node strictly below `id`, for a folder whose contents are not walked.
    pub fn unreadable_below(&self, id: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut pending = vec![id];
        while let Some(parent) = pending.pop() {
            for child in self.children(parent) {
                let node = self.node(child);
                if node.is_unreadable() {
                    found.push(child);
                }
                if node.kind() == EntryKind::Directory {
                    pending.push(child);
                }
            }
        }
        found
    }
}

#[cfg(windows)]
fn name_eq(left: &OsStr, right: &OsStr) -> bool {
    match (left.to_str(), right.to_str()) {
        (Some(left), Some(right)) => left.eq_ignore_ascii_case(right),
        _ => left
            .to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy()),
    }
}

#[cfg(not(windows))]
fn name_eq(left: &OsStr, right: &OsStr) -> bool {
    left == right
}
