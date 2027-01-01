//! Applies USN (change journal) records to a saved Fast-scan tree so a rescan only
//! needs to touch files that changed since the saved journal checkpoint.

use std::{
    collections::HashMap,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use timberstat_diskprobe::file_stat;
use timberstat_diskprobe::usn::{self, JournalStatus, UsnChange};
use timberstat_filesystem::{EntryKind, FileIdentity, FileTree, Metadata, NewEntry, NodeId};
use timberstat_scan_history::JournalCheckpoint;

const ROOT_RECORD: u64 = 5;
const RECORD_NUMBER_MASK: u64 = (1u64 << 48) - 1;

fn bad(message: &str) -> io::Error {
    io::Error::other(message.to_string())
}

fn parent_is_root(reference: u64) -> bool {
    reference & RECORD_NUMBER_MASK == ROOT_RECORD
}

/// Errors when the journal no longer holds every change since `checkpoint`: it belongs to
/// another volume or was recreated, or it has wrapped past that point.
fn check_checkpoint(status: &JournalStatus, checkpoint: JournalCheckpoint) -> io::Result<()> {
    if status.journal_id != checkpoint.journal_id {
        return Err(bad("the USN journal was recreated since the saved scan"));
    }
    if checkpoint.next_usn < status.first_usn || checkpoint.next_usn > status.next_usn {
        return Err(bad("the saved USN checkpoint is outside the journal"));
    }
    Ok(())
}

/// False only when `tree` was read from a volume other than the one with `live_serial`.
/// Windows reports the low half of the NTFS serial number that the file table carries.
pub fn same_volume(tree: &FileTree, live_serial: Option<u32>) -> bool {
    let kept = tree
        .attached_ids()
        .find_map(|id| Some(tree.node(id)?.identity()?.volume));
    match (kept, live_serial) {
        (Some(kept), Some(live)) => kept as u32 == live,
        _ => true,
    }
}

/// [`same_volume`] for the volume now mounted at `root`. False when `root` cannot be read.
pub fn volume_still_mounted(tree: &FileTree, root: &Path) -> bool {
    root.is_dir() && same_volume(tree, usn::volume_serial(root).ok())
}

/// Applies every journal change since `checkpoint` to `tree`, which must be a tree whose
/// nodes carry NTFS file references (`identity.file_id`). Returns the checkpoint to save
/// with the updated tree. Errors mean the caller should do a full scan instead.
pub fn apply_journal_changes(
    tree: &mut FileTree,
    root: &Path,
    letter: char,
    checkpoint: JournalCheckpoint,
    ignore: u64,
) -> io::Result<JournalCheckpoint> {
    let status = usn::status(letter)?;
    check_checkpoint(&status, checkpoint)?;

    let mut records = Vec::new();
    let resume = usn::changes_since_visiting(
        letter,
        status.journal_id,
        checkpoint.next_usn,
        ignore,
        |change| records.push(change),
    )?;
    let checkpoint = JournalCheckpoint {
        journal_id: status.journal_id,
        next_usn: resume,
    };

    let mut by_ref: HashMap<u64, NodeId> = HashMap::new();
    let mut volume_serial = 0u64;
    for id in tree.attached_ids() {
        if let Some(identity) = tree.node(id).and_then(|node| node.identity()) {
            by_ref.insert(identity.file_id, id);
            if volume_serial == 0 {
                volume_serial = identity.volume;
            }
        }
    }
    if by_ref.is_empty() {
        return Err(bad("the saved tree has no file references"));
    }

    // Latest record per file reference wins: it carries the file's final name and parent.
    let mut pending: HashMap<u64, UsnChange> = HashMap::new();
    for change in records {
        if change.name.is_empty() {
            continue;
        }
        pending.insert(change.file_reference, change);
    }

    let mut applier = Applier {
        tree,
        root,
        by_ref,
        pending,
        volume_serial,
    };
    let keys: Vec<u64> = applier.pending.keys().copied().collect();
    for key in keys {
        if applier.pending.contains_key(&key) {
            applier.apply_one(key, 0)?;
        }
    }
    applier.tree.roll_up();
    Ok(checkpoint)
}

struct Applier<'a> {
    tree: &'a mut FileTree,
    root: &'a Path,
    by_ref: HashMap<u64, NodeId>,
    pending: HashMap<u64, UsnChange>,
    volume_serial: u64,
}

impl Applier<'_> {
    fn apply_one(&mut self, frn: u64, depth: usize) -> io::Result<Option<NodeId>> {
        if depth > 128 {
            return Err(bad("USN change chain is too deep"));
        }
        let Some(change) = self.pending.remove(&frn) else {
            return Ok(self.by_ref.get(&frn).copied());
        };
        let parent_node = if parent_is_root(change.parent_reference) {
            NodeId::ROOT
        } else if let Some(&id) = self.by_ref.get(&change.parent_reference) {
            if !self.tree.is_attached(id) {
                return Err(bad("USN parent is no longer in the saved tree"));
            }
            id
        } else if self.pending.contains_key(&change.parent_reference) {
            let parent_frn = change.parent_reference;
            self.apply_one(parent_frn, depth + 1)?
                .ok_or_else(|| bad("USN parent could not be created"))?
        } else {
            return Err(bad("USN change names a parent missing from the saved tree"));
        };
        let parent_path = if parent_node == NodeId::ROOT {
            self.root.to_path_buf()
        } else {
            node_path(self.tree, self.root, parent_node)?
        };
        let path = parent_path.join(&change.name);

        let existing = self
            .by_ref
            .get(&frn)
            .copied()
            .filter(|id| self.tree.is_attached(*id));
        let details = match query(&path, frn) {
            Ok(Some(details)) => details,
            Ok(None) => {
                if let Some(id) = existing {
                    self.tree
                        .detach(id)
                        .map_err(|error| bad(&error.to_string()))?;
                }
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let identity = FileIdentity {
            volume: self.volume_serial,
            file_id: frn,
        };
        if let Some(id) = existing {
            let node = self
                .tree
                .node(id)
                .ok_or_else(|| bad("tree node vanished"))?;
            let same_name = self.tree.name(id) == Some(change.name.as_os_str());
            let same_parent = node.parent() == Some(parent_node);
            if node.kind() != details.kind {
                return Err(bad("USN file changed kind; full scan needed"));
            }
            if !same_name || !same_parent {
                self.tree
                    .move_node(id, parent_node, change.name)
                    .map_err(|error| bad(&error.to_string()))?;
            }
            self.tree
                .update_node(
                    id,
                    details.logical,
                    details.physical,
                    details.metadata,
                    false,
                )
                .map_err(|error| bad(&error.to_string()))?;
            return Ok(Some(id));
        }
        let id = self
            .tree
            .add_child(
                parent_node,
                NewEntry {
                    name: change.name,
                    kind: details.kind,
                    logical_size: details.logical,
                    physical_size: details.physical,
                    identity: Some(identity),
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: details.metadata,
                },
            )
            .map_err(|error| bad(&error.to_string()))?;
        self.by_ref.insert(frn, id);
        Ok(Some(id))
    }
}

struct Details {
    kind: EntryKind,
    logical: u64,
    physical: Option<u64>,
    metadata: Metadata,
}

/// Reads the current on-disk details of `path`, or `None` when the path no longer exists
/// or now belongs to a different file reference.
fn query(path: &Path, frn: u64) -> io::Result<Option<Details>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    #[cfg(not(windows))]
    let _ = frn;
    #[cfg(windows)]
    match usn::file_reference(path) {
        Ok(index) if index != frn => return Ok(None),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let file_type = meta.file_type();
    let kind = if file_type.is_symlink() {
        EntryKind::Symlink
    } else if file_type.is_dir() {
        EntryKind::Directory
    } else {
        EntryKind::File
    };
    let (logical, physical) = if kind == EntryKind::Directory {
        (0, Some(0))
    } else {
        let logical = meta.len();
        let allocated = file_stat::allocated_size(path).unwrap_or(logical);
        (logical, Some(allocated))
    };
    let modified_unix_secs = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64);
    let readonly = meta.permissions().readonly();
    let metadata = Metadata {
        modified_unix_secs,
        readonly,
        unix_mode: None,
        windows_attributes: None,
    };
    #[cfg(windows)]
    let metadata = {
        use std::os::windows::fs::MetadataExt;
        Metadata {
            windows_attributes: Some(meta.file_attributes()),
            ..metadata
        }
    };
    Ok(Some(Details {
        kind,
        logical,
        physical,
        metadata,
    }))
}

fn node_path(tree: &FileTree, root: &Path, id: NodeId) -> io::Result<PathBuf> {
    let mut parts: Vec<OsString> = Vec::new();
    let mut current = Some(id);
    while let Some(node_id) = current {
        if node_id == tree.root() {
            break;
        }
        if !tree.is_attached(node_id) {
            return Err(bad("tree node is detached"));
        }
        let node = tree
            .node(node_id)
            .ok_or_else(|| bad("tree node is missing"))?;
        parts.push(
            tree.name(node_id)
                .ok_or_else(|| bad("tree node is missing"))?
                .to_os_string(),
        );
        current = node.parent();
    }
    let mut path = root.to_path_buf();
    for part in parts.iter().rev() {
        path.push(part);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree_with(newest_parent_first: bool) -> (FileTree, NodeId, NodeId, NodeId, NodeId) {
        use timberstat_filesystem::{EntryKind, Metadata, NewEntry, NodeId};
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("C:"),
            Metadata::default(),
        ));
        let dir_a = tree
            .add_child(
                NodeId::ROOT,
                NewEntry {
                    name: OsString::from("a"),
                    kind: EntryKind::Directory,
                    logical_size: 0,
                    physical_size: Some(0),
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                },
            )
            .unwrap();
        let dir_b = tree
            .add_child(
                NodeId::ROOT,
                NewEntry {
                    name: OsString::from("b"),
                    kind: EntryKind::Directory,
                    logical_size: 0,
                    physical_size: Some(0),
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                },
            )
            .unwrap();
        let file = tree
            .add_child(
                dir_a,
                NewEntry {
                    name: OsString::from("x.txt"),
                    kind: EntryKind::File,
                    logical_size: 10,
                    physical_size: Some(4096),
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                },
            )
            .unwrap();
        let newer = tree
            .add_child(
                dir_b,
                NewEntry {
                    name: OsString::from("newer"),
                    kind: EntryKind::Directory,
                    logical_size: 0,
                    physical_size: Some(0),
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                },
            )
            .unwrap();
        tree.roll_up();
        let _ = newest_parent_first;
        (tree, dir_a, dir_b, file, newer)
    }

    #[test]
    fn moving_a_file_to_a_newer_directory_keeps_totals_right() {
        let (mut tree, dir_a, dir_b, file, newer) = tree_with(true);
        tree.move_node(file, newer, OsString::from("moved.txt"))
            .unwrap();
        tree.update_node(file, 50, Some(8192), Metadata::default(), false)
            .unwrap();
        tree.roll_up();
        let root = tree.node(NodeId::ROOT).unwrap().totals();
        assert_eq!(root.files, 1);
        assert_eq!(root.logical, 50);
        assert_eq!(root.physical, 8192);
        let a = tree.node(dir_a).unwrap().totals();
        assert_eq!(a.files, 0);
        assert_eq!(a.logical, 0);
        let b = tree.node(dir_b).unwrap().totals();
        assert_eq!(b.logical, 50);
        assert_eq!(tree.node(newer).unwrap().totals().logical, 50);
        assert_eq!(
            tree.path_of(file).unwrap(),
            PathBuf::from("C:")
                .join("b")
                .join("newer")
                .join("moved.txt")
        );
    }

    #[test]
    fn moving_a_directory_into_its_own_child_is_rejected() {
        let (mut tree, dir_a, _, _, _) = tree_with(false);
        let child = tree
            .add_child(
                dir_a,
                NewEntry {
                    name: OsString::from("sub"),
                    kind: EntryKind::Directory,
                    logical_size: 0,
                    physical_size: Some(0),
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                },
            )
            .unwrap();
        assert!(matches!(
            tree.move_node(dir_a, child, OsString::from("a")),
            Err(timberstat_filesystem::TreeError::WouldCycle(_))
        ));
    }

    fn journal() -> JournalStatus {
        JournalStatus {
            journal_id: 7,
            first_usn: 1_000,
            next_usn: 5_000,
        }
    }

    fn check(journal_id: u64, next_usn: i64) -> io::Result<()> {
        check_checkpoint(
            &journal(),
            JournalCheckpoint {
                journal_id,
                next_usn,
            },
        )
    }

    #[test]
    fn a_checkpoint_the_journal_still_covers_is_caught_up() {
        assert!(check(7, 1_000).is_ok());
        assert!(check(7, 5_000).is_ok());
    }

    #[test]
    fn a_wrapped_journal_needs_a_full_read() {
        assert!(check(7, 999).is_err());
    }

    #[test]
    fn another_volume_or_a_recreated_journal_needs_a_full_read() {
        assert!(check(8, 2_000).is_err());
        // A position the journal has not reached belongs to some other volume.
        assert!(check(7, 5_001).is_err());
    }

    #[test]
    fn a_kept_scan_of_another_volume_is_told_apart() {
        let mut tree = FileTree::with_root(NewEntry::directory("C:".into(), Metadata::default()));
        tree.add_child(
            NodeId::ROOT,
            NewEntry {
                identity: Some(FileIdentity {
                    volume: 0xAAAA_BBBB_1234_5678,
                    file_id: 40,
                }),
                ..NewEntry::directory("a".into(), Metadata::default())
            },
        )
        .unwrap();
        // Windows reports the low half of the serial that the file table carries.
        assert!(same_volume(&tree, Some(0x1234_5678)));
        assert!(!same_volume(&tree, Some(0x9999_9999)));
        // With no serial on either side there is nothing to hold against the scan.
        assert!(same_volume(&tree, None));
        let bare = FileTree::with_root(NewEntry::directory("C:".into(), Metadata::default()));
        assert!(same_volume(&bare, Some(1)));
    }

    #[test]
    fn only_record_five_is_the_root_parent() {
        assert!(parent_is_root((3u64 << 48) | 5));
        assert!(!parent_is_root((3u64 << 48) | 6));
    }
}
