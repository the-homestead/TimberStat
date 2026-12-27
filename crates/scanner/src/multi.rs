//! Multi-root scans and in-place subtree refresh. Both use any
//! [`FileSystemScanner`] and the graft operations in `timberstat_filesystem`.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use timberstat_filesystem::{EntryKind, FileTree, Metadata, NewEntry, NodeId, TreeError};

use crate::{
    FileSystemScanner,
    types::{
        CancelToken, MAX_RECORDED_ISSUES, ScanError, ScanOptions, ScanOutput, ScanProgress,
        ScanReport,
    },
};

/// Name of the synthetic root that holds every folder of a multi-root scan.
pub const MERGED_ROOT_NAME: &str = "Scanned folders";

/// Scans each root and merges the results under one synthetic root.
///
/// Each root keeps its own name as a child of the synthetic root. Roots must not
/// overlap: a root equal to, or inside, another one would count its files twice,
/// so that is an error. Comparison is case-insensitive on Windows.
///
/// Hard links are charged physically once per root. A hard link whose other path
/// lies in a different root is charged again. That is the only known double count.
/// Any failure in any root fails the whole scan, and no partial tree is returned.
pub fn scan_roots(
    scanner: &dyn FileSystemScanner,
    roots: &[PathBuf],
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanOutput, ScanError> {
    if roots.is_empty() {
        return Err(ScanError::NoRoots);
    }
    check_overlap(roots)?;

    let mut tree = FileTree::with_root(synthetic_root());
    let mut report = ScanReport::new();
    let mut done = ScanProgress::default();
    for root in roots {
        let mut last = ScanProgress::default();
        let output = scanner.scan(root, options, cancel, &mut |now| {
            last = now;
            progress(ScanProgress {
                entries_visited: done.entries_visited + now.entries_visited,
                directories_read: done.directories_read + now.directories_read,
            });
        })?;
        done.entries_visited += output.report.entries_visited;
        done.directories_read += last.directories_read;
        tree.graft(tree.root(), &output.tree)?;
        absorb(&mut report, output.report);
    }
    tree.roll_up();
    // The provenance names the first root; the whole scan is one method.
    tree.set_provenance(timberstat_filesystem::ScanProvenance::now(
        scanner.method(),
        roots[0].as_path(),
    ));
    Ok(ScanOutput { tree, report })
}

/// Rescans one directory of a tree and replaces its contents in place.
///
/// `scan_root` is the folder the tree was scanned from. The node's folder on disk
/// is found by walking its names up to the root. Exclusions in `options` apply
/// again. The node keeps its id, and the rest of the tree is untouched.
///
/// On error (folder gone, cancelled, not a directory) the tree is left unchanged.
/// Returns the report of the subtree scan.
pub fn rescan_subtree(
    scanner: &dyn FileSystemScanner,
    tree: &mut FileTree,
    node: NodeId,
    scan_root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanReport, ScanError> {
    if !tree.is_attached(node) {
        return Err(TreeError::UnknownNode(node).into());
    }
    let kind = tree.node(node).map(|n| n.kind());
    if kind != Some(EntryKind::Directory) {
        return Err(TreeError::NotADirectory(node).into());
    }
    let disk_path = disk_path_of(tree, node, scan_root);
    let fresh = scanner.scan(&disk_path, options, cancel, progress)?;
    tree.replace_subtree(node, &fresh.tree)?;
    tree.roll_up();
    Ok(fresh.report)
}

/// The on-disk path of a node: `scan_root` followed by the names from the root down to it.
fn disk_path_of(tree: &FileTree, node: NodeId, scan_root: &Path) -> PathBuf {
    let mut names: Vec<OsString> = Vec::new();
    let mut current = node;
    while current != tree.root() {
        let Some(entry) = tree.node(current) else {
            break;
        };
        let Some(name) = tree.name(current) else {
            break;
        };
        names.push(name.to_os_string());
        match entry.parent() {
            Some(parent) => current = parent,
            None => break,
        }
    }
    let mut path = scan_root.to_path_buf();
    for name in names.iter().rev() {
        path.push(name);
    }
    path
}

fn synthetic_root() -> NewEntry {
    let mut entry = NewEntry::directory(OsString::from(MERGED_ROOT_NAME), Metadata::default());
    // Like Unix directories, the synthetic root reports a zero physical size of its own.
    entry.physical_size = Some(0);
    entry
}

fn check_overlap(roots: &[PathBuf]) -> Result<(), ScanError> {
    let keys: Vec<PathBuf> = roots.iter().map(|root| comparison_key(root)).collect();
    for (i, first) in keys.iter().enumerate() {
        for (j, second) in keys.iter().enumerate().skip(i + 1) {
            if first.starts_with(second) || second.starts_with(first) {
                return Err(ScanError::OverlappingRoots(
                    roots[i].clone(),
                    roots[j].clone(),
                ));
            }
        }
    }
    Ok(())
}

fn comparison_key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

/// Adds a sub-scan's counters and issues to the merged report, keeping the issue cap.
fn absorb(merged: &mut ScanReport, part: ScanReport) {
    merged.entries_visited += part.entries_visited;
    merged.hardlink_duplicates += part.hardlink_duplicates;
    merged.mount_points_skipped += part.mount_points_skipped;
    merged.dropped_issues += part.dropped_issues;
    for issue in part.issues {
        if merged.issues.len() < MAX_RECORDED_ISSUES {
            merged.issues.push(issue);
        } else {
            merged.dropped_issues += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_and_equal_roots_overlap() {
        let outer = PathBuf::from("/data/a");
        let inner = PathBuf::from("/data/a/b");
        assert!(check_overlap(&[outer.clone(), inner.clone()]).is_err());
        assert!(check_overlap(&[outer.clone(), outer]).is_err());
    }

    #[test]
    fn sibling_roots_with_shared_name_prefix_do_not_overlap() {
        let roots = [PathBuf::from("/data/a"), PathBuf::from("/data/ab")];
        assert!(check_overlap(&roots).is_ok());
    }

    #[test]
    fn disk_path_joins_names_below_the_scan_root() {
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("root"),
            Metadata::default(),
        ));
        let sub = tree
            .add_child(
                tree.root(),
                NewEntry::directory(OsString::from("sub"), Metadata::default()),
            )
            .unwrap();
        let deep = tree
            .add_child(
                sub,
                NewEntry::directory(OsString::from("deep"), Metadata::default()),
            )
            .unwrap();
        let scan_root = Path::new("base").join("root");
        assert_eq!(disk_path_of(&tree, tree.root(), &scan_root), scan_root);
        assert_eq!(
            disk_path_of(&tree, deep, &scan_root),
            scan_root.join("sub").join("deep")
        );
    }
}
