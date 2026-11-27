//! Turns a scanned tree into the work items the pipeline reads.

use std::path::Path;

use timberstat_fileops::WorkItem;
use timberstat_filesystem::{EntryKind, FileTree};

/// One work item per attached regular file in `tree`. Paths are resolved
/// against `base`, the on-disk folder that holds the scan root (see
/// `timberstat_fileops::tree_base`). Folders, links and special entries are left out.
pub fn file_items(tree: &FileTree, base: &Path) -> Vec<WorkItem> {
    work_items(tree, base, |kind| kind == EntryKind::File)
}

/// Work items for the folders and the links or special entries of `tree`, the
/// inputs the duplicate-folder analysis needs. Pass them with [`file_items`] to
/// `find_duplicates`. A link or special entry keeps its folders out of matching.
pub fn folder_items(tree: &FileTree, base: &Path) -> Vec<WorkItem> {
    work_items(tree, base, |kind| kind != EntryKind::File)
}

fn work_items(tree: &FileTree, base: &Path, keep: impl Fn(EntryKind) -> bool) -> Vec<WorkItem> {
    tree.attached_ids()
        .filter_map(|id| {
            let node = tree.node(id)?;
            if !keep(node.kind()) {
                return None;
            }
            Some(WorkItem {
                id,
                parent: node.parent(),
                path: base.join(tree.path_of(id)?),
                kind: node.kind(),
                logical: node.logical_size(),
                physical: node.physical_size(),
                identity: node.identity(),
            })
        })
        .collect()
}
