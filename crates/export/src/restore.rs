//! Rebuilds a live [`FileTree`] from a persisted [`Scan`]. This is the inverse of
//! [`Scan::from_tree`] for every field the JSON export writes, so a scan that was exported and
//! imported shows the same names, sizes, kinds and totals as the original.

use timberstat_filesystem::{FileTree, Metadata, NewEntry, NodeId};
use timberstat_scan_history::{Scan, ScanEntry};

use crate::{ExportError, document::validate_hierarchy};

/// Builds the arena tree for `scan`. Entry 0 is the root, and every parent index is smaller than
/// its child's, so each entry attaches to a directory that is already in the tree.
pub fn scan_to_tree(scan: &Scan) -> Result<FileTree, ExportError> {
    validate_hierarchy(scan)?;
    let mut tree = FileTree::with_root(new_entry(&scan.entries[0]));
    let mut ids: Vec<NodeId> = Vec::with_capacity(scan.len());
    ids.push(tree.root());
    for (index, entry) in scan.entries.iter().enumerate().skip(1) {
        let parent = entry
            .parent
            .and_then(|parent| ids.get(parent as usize).copied())
            .ok_or_else(|| {
                ExportError::InvalidScan(format!("entry {index} has no built parent"))
            })?;
        let id = tree
            .add_child(parent, new_entry(entry))
            .map_err(|error| ExportError::InvalidScan(format!("entry {index}: {error}")))?;
        ids.push(id);
    }
    tree.roll_up();
    Ok(tree)
}

fn new_entry(entry: &ScanEntry) -> NewEntry {
    NewEntry {
        name: entry.name.clone(),
        kind: entry.kind,
        logical_size: entry.logical_size,
        physical_size: entry.physical_size,
        identity: entry.identity,
        hardlink_duplicate: entry.hardlink_duplicate,
        unreadable: entry.unreadable,
        metadata: Metadata {
            modified_unix_secs: entry.modified_unix_secs,
            readonly: entry.readonly,
            unix_mode: None,
            windows_attributes: entry.windows_attributes,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use timberstat_filesystem::EntryKind;
    use timberstat_scan_history::{ScanMethod, ScanProvenance};

    fn entry(parent: Option<u32>, name: &str, kind: EntryKind, size: u64) -> ScanEntry {
        ScanEntry {
            parent,
            name: name.into(),
            kind,
            logical_size: size,
            physical_size: Some(size),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            modified_unix_secs: Some(1_700_000_000),
            readonly: false,
            windows_attributes: None,
        }
    }

    fn scan(entries: Vec<ScanEntry>) -> Scan {
        Scan::new(
            ScanProvenance {
                method: ScanMethod::GenericTraversal,
                timestamp_unix_secs: 1,
                root: "root".into(),
            },
            entries,
        )
    }

    #[test]
    fn rebuilt_tree_has_the_scanned_names_sizes_and_totals() {
        let source = scan(vec![
            entry(None, "root", EntryKind::Directory, 0),
            entry(Some(0), "a.bin", EntryKind::File, 300),
            entry(Some(0), "sub", EntryKind::Directory, 0),
            entry(Some(2), "b.bin", EntryKind::File, 700),
        ]);
        let tree = scan_to_tree(&source).expect("valid scan rebuilds");

        assert_eq!(tree.len(), 4);
        let root = tree.node(tree.root()).expect("root");
        assert_eq!(root.totals().logical, 1000);
        assert_eq!(root.totals().files, 2);
        assert_eq!(root.totals().directories, 2);
        let names: Vec<_> = tree
            .children(tree.root())
            .map(|id| {
                tree.node(id)
                    .expect("child")
                    .name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, ["a.bin", "sub"]);
    }

    #[test]
    fn rebuilt_tree_converts_back_to_the_same_record() {
        let source = scan(vec![
            entry(None, "root", EntryKind::Directory, 0),
            entry(Some(0), "x", EntryKind::File, 5),
        ]);
        let tree = scan_to_tree(&source).expect("rebuilds");
        let again = Scan::from_tree(source.provenance.clone(), &tree).expect("from tree");
        assert_eq!(again.entries, source.entries);
    }

    #[test]
    fn a_file_cannot_hold_children() {
        let source = scan(vec![
            entry(None, "root", EntryKind::Directory, 0),
            entry(Some(0), "file", EntryKind::File, 1),
            entry(Some(1), "child", EntryKind::File, 1),
        ]);
        let error = scan_to_tree(&source).expect_err("file parent must be rejected");
        assert!(matches!(error, ExportError::InvalidScan(_)));
    }

    #[test]
    fn a_scan_without_a_root_is_rejected() {
        let error = scan_to_tree(&scan(Vec::new())).expect_err("empty scan");
        assert!(matches!(error, ExportError::InvalidScan(_)));
    }
}
