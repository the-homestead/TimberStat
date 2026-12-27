//! Turns selected tree nodes into work items and preview totals.
//!
//! Everything here reads the in-memory tree only. Callers run it on a worker
//! thread; the UI thread never walks a large selection.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use timberstat_filesystem::{EntryKind, FileIdentity, FileTree, NodeId};

use crate::model::{PlanError, Preview, WorkItem};

/// How many paths a preview lists before it reports the rest as hidden.
pub const DEFAULT_PREVIEW_CAP: usize = 200;

/// Drops duplicate roots and roots that sit under another selected root, so
/// nothing is counted or deleted twice. Refuses the scan root and detached nodes.
pub fn normalize_roots(tree: &FileTree, roots: &[NodeId]) -> Result<Vec<NodeId>, PlanError> {
    if roots.is_empty() {
        return Err(PlanError::NothingSelected);
    }
    let selected: HashSet<NodeId> = roots.iter().copied().collect();
    let mut kept: Vec<NodeId> = Vec::new();
    for &root in roots {
        if !tree.is_attached(root) {
            return Err(PlanError::Detached(root));
        }
        if root == tree.root() {
            return Err(PlanError::ScanRoot);
        }
        if has_selected_ancestor(tree, root, &selected) || kept.contains(&root) {
            continue;
        }
        kept.push(root);
    }
    Ok(kept)
}

fn has_selected_ancestor(tree: &FileTree, id: NodeId, selected: &HashSet<NodeId>) -> bool {
    let mut current = tree.node(id).and_then(|node| node.parent());
    while let Some(ancestor) = current {
        if selected.contains(&ancestor) {
            return true;
        }
        current = tree.node(ancestor).and_then(|node| node.parent());
    }
    false
}

/// The on-disk directory that contains the tree's root folder: the scan root's
/// parent. Tree paths are relative to it, because a tree root is named by its
/// own file name.
pub fn tree_base(scan_root: &Path) -> PathBuf {
    scan_root
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf)
}

/// Every entry under the normalized roots, roots' subtrees in bottom-up order.
/// `base` is the on-disk directory from [`tree_base`].
pub fn collect_items(
    tree: &FileTree,
    roots: &[NodeId],
    base: &Path,
) -> Result<Vec<WorkItem>, PlanError> {
    let mut items = Vec::new();
    for root in normalize_roots(tree, roots)? {
        collect_subtree(tree, root, base, &mut items);
    }
    Ok(items)
}

/// Appends `root` and everything under it to `items`, children before their parent. `root` must
/// be an attached node of `tree`.
pub(crate) fn collect_subtree(
    tree: &FileTree,
    root: NodeId,
    base: &Path,
    items: &mut Vec<WorkItem>,
) {
    let ids = tree.subtree_bottom_up(root);
    let start = items.len();
    // Each folder's path is built once, and its children add their own name to it.
    let mut folders: HashMap<NodeId, PathBuf> = HashMap::new();
    for &id in ids.iter().rev() {
        let Some(node) = tree.node(id) else {
            continue;
        };
        let path = match node.parent().and_then(|parent| folders.get(&parent)) {
            Some(folder) => folder.join(tree.name(id).unwrap_or(std::ffi::OsStr::new(""))),
            None => base.join(tree.path_of(id).unwrap_or_default()),
        };
        if node.kind() == EntryKind::Directory {
            folders.insert(id, path.clone());
        }
        items.push(WorkItem {
            id,
            parent: node.parent(),
            path,
            kind: node.kind(),
            logical: node.logical_size(),
            physical: node.physical_size(),
            identity: node.identity(),
        });
    }
    items[start..].reverse();
}

/// The preview of the subtrees under `roots`, which must be normalized. It gives the same result
/// as [`summarize`] over [`collect_items`], but builds a path only for the entries it lists, so a
/// folder with millions of entries previews at once.
pub(crate) fn preview_subtrees(
    tree: &FileTree,
    roots: &[NodeId],
    base: &Path,
    cap: usize,
) -> Preview {
    let mut preview = Preview {
        physical_known: true,
        ..Preview::default()
    };
    // Selected entries that have an identity, to find hard links that survive the delete.
    let mut linked: Vec<(NodeId, FileIdentity, u64)> = Vec::new();
    let mut stack: Vec<NodeId> = roots.to_vec();
    while let Some(id) = stack.pop() {
        stack.extend(tree.children(id));
        let Some(node) = tree.node(id) else {
            continue;
        };
        match node.kind() {
            EntryKind::File => preview.files += 1,
            EntryKind::Directory => preview.directories += 1,
            EntryKind::Symlink | EntryKind::Other => preview.links_and_other += 1,
        }
        preview.logical = preview.logical.saturating_add(node.logical_size());
        match node.physical_size() {
            Some(bytes) => {
                preview.physical = preview.physical.saturating_add(bytes);
                preview.reclaimable = preview.reclaimable.saturating_add(bytes);
            }
            None => preview.physical_known = false,
        }
        if let Some(identity) = node.identity() {
            linked.push((id, identity, node.physical_size().unwrap_or(0)));
        }
    }

    if !linked.is_empty() {
        let in_plan: HashSet<NodeId> = linked.iter().map(|(id, ..)| *id).collect();
        let identities: HashSet<FileIdentity> =
            linked.iter().map(|(_, identity, _)| *identity).collect();
        let shared_outside: HashSet<FileIdentity> = tree
            .attached_ids()
            .filter(|id| !in_plan.contains(id))
            .filter_map(|id| tree.node(id)?.identity())
            .filter(|identity| identities.contains(identity))
            .collect();
        for (_, identity, bytes) in &linked {
            if shared_outside.contains(identity) {
                preview.reclaimable = preview.reclaimable.saturating_sub(*bytes);
            }
        }
    }

    preview.paths_shown = first_paths(tree, roots, base, cap);
    let total = usize::try_from(preview.entry_count()).unwrap_or(usize::MAX);
    preview.paths_hidden = total.saturating_sub(preview.paths_shown.len());
    preview
}

/// The first `cap` paths under `roots` in sorted order. Paths sort folder by folder, so walking
/// each folder's children by name visits them in that order and can stop early.
fn first_paths(tree: &FileTree, roots: &[NodeId], base: &Path, cap: usize) -> Vec<PathBuf> {
    let mut stack: Vec<(PathBuf, NodeId)> = roots
        .iter()
        .filter_map(|&id| Some((base.join(tree.path_of(id)?), id)))
        .collect();
    // The last entry is visited first.
    stack.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut shown = Vec::new();
    while shown.len() < cap {
        let Some((path, id)) = stack.pop() else {
            break;
        };
        let mut children: Vec<_> = tree
            .children(id)
            .filter_map(|child| Some((tree.name(child)?, child)))
            .collect();
        children.sort_unstable_by_key(|&(name, _)| std::cmp::Reverse(name));
        stack.extend(
            children
                .into_iter()
                .map(|(name, child)| (path.join(name), child)),
        );
        shown.push(path);
    }
    shown
}

/// Preview totals for a set of items. `tree` is needed only to see which hard
/// links are also reachable from outside the selection.
pub fn summarize(tree: &FileTree, items: &[WorkItem], cap: usize) -> Preview {
    let in_plan: HashSet<NodeId> = items.iter().map(|item| item.id).collect();
    let plan_identities: HashSet<FileIdentity> =
        items.iter().filter_map(|item| item.identity).collect();

    let mut shared_outside: HashSet<FileIdentity> = HashSet::new();
    if !plan_identities.is_empty() {
        for id in tree.attached_ids() {
            if in_plan.contains(&id) {
                continue;
            }
            if let Some(identity) = tree.node(id).and_then(|node| node.identity())
                && plan_identities.contains(&identity)
            {
                shared_outside.insert(identity);
            }
        }
    }

    let mut preview = Preview {
        physical_known: true,
        ..Preview::default()
    };
    for item in items {
        match item.kind {
            EntryKind::File => preview.files += 1,
            EntryKind::Directory => preview.directories += 1,
            EntryKind::Symlink | EntryKind::Other => preview.links_and_other += 1,
        }
        preview.logical = preview.logical.saturating_add(item.logical);
        match item.physical {
            Some(bytes) => {
                preview.physical = preview.physical.saturating_add(bytes);
                let freed_by_op = item
                    .identity
                    .is_none_or(|identity| !shared_outside.contains(&identity));
                if freed_by_op {
                    preview.reclaimable = preview.reclaimable.saturating_add(bytes);
                }
            }
            None => preview.physical_known = false,
        }
    }

    let mut sorted: Vec<&PathBuf> = items.iter().map(|item| &item.path).collect();
    sorted.sort_unstable();
    preview.paths_hidden = sorted.len().saturating_sub(cap);
    preview.paths_shown = sorted.into_iter().take(cap).cloned().collect();
    preview
}
