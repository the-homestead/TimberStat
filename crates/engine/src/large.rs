//! The largest files in a scanned tree, shared by every front end.
//!
//! Selection works on `(size, node)` pairs and never builds a path for a file that cannot win:
//! a partial select finds the cut-off size in linear time, and only the files at or above it
//! get their paths, which settle ties. A 2.8 million file tree costs one pass instead of 2.8
//! million path strings and a full sort.

use std::{cmp::Reverse, path::PathBuf};

use timberstat_filesystem::{EntryKind, FileTree, NodeId};

/// One file among the largest: its node, its full path and its logical size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LargeFile {
    pub node: NodeId,
    pub path: PathBuf,
    pub logical_size: u64,
}

/// The `top` largest files by logical size, largest first, equal sizes ordered by path.
pub fn largest_files(tree: &FileTree, top: usize) -> Vec<LargeFile> {
    if top == 0 {
        return Vec::new();
    }
    let mut sized: Vec<(u64, NodeId)> = tree
        .attached_ids()
        .filter_map(|id| {
            let node = tree.node(id)?;
            (node.kind() == EntryKind::File).then(|| (node.logical_size(), id))
        })
        .collect();
    if sized.len() > top {
        // After this, the `top`-th largest size sits at `top - 1`; keep every file that ties it,
        // so the path order among equal sizes is the same as a full sort's.
        sized.select_nth_unstable_by_key(top - 1, |&(size, _)| Reverse(size));
        let cutoff = sized[top - 1].0;
        sized.retain(|&(size, _)| size >= cutoff);
    }
    let mut files: Vec<LargeFile> = sized
        .into_iter()
        .filter_map(|(logical_size, node)| {
            Some(LargeFile {
                node,
                path: tree.path_of(node)?,
                logical_size,
            })
        })
        .collect();
    files.sort_by(|left, right| {
        right
            .logical_size
            .cmp(&left.logical_size)
            .then_with(|| left.path.cmp(&right.path))
    });
    files.truncate(top);
    files
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use timberstat_filesystem::{Metadata, NewEntry};

    use super::*;

    fn tree_with(sizes: &[(&str, u64)]) -> FileTree {
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("root"),
            Metadata::default(),
        ));
        let dir = tree
            .add_child(
                NodeId::ROOT,
                NewEntry::directory(OsString::from("d"), Metadata::default()),
            )
            .unwrap();
        for (name, size) in sizes {
            tree.add_child(
                dir,
                NewEntry {
                    name: OsString::from(*name),
                    kind: EntryKind::File,
                    logical_size: *size,
                    physical_size: Some(*size),
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                },
            )
            .unwrap();
        }
        tree
    }

    fn names(files: &[LargeFile]) -> Vec<String> {
        files
            .iter()
            .map(|file| {
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn picks_the_largest_in_order() {
        let tree = tree_with(&[("a", 5), ("b", 50), ("c", 20), ("d", 1)]);
        let top = largest_files(&tree, 2);
        assert_eq!(names(&top), ["b", "c"]);
        assert_eq!(top[0].logical_size, 50);
    }

    #[test]
    fn ties_at_the_cutoff_follow_path_order() {
        let tree = tree_with(&[("z", 9), ("m", 9), ("a", 9), ("big", 100)]);
        assert_eq!(names(&largest_files(&tree, 3)), ["big", "a", "m"]);
    }

    #[test]
    fn asking_for_more_than_exist_returns_all_and_zero_returns_none() {
        let tree = tree_with(&[("a", 1), ("b", 2)]);
        assert_eq!(names(&largest_files(&tree, 10)), ["b", "a"]);
        assert!(largest_files(&tree, 0).is_empty());
    }
}
