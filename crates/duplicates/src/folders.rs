//! Duplicate folders. Two folders are duplicates when they hold the same
//! relative paths, the same kinds of entry, and byte-identical files.
//!
//! This stage reads no file again. It works from the byte-verified file groups
//! of the same run: each file maps to its group index, and a folder's
//! signature is the sorted list of (relative path, group index) for everything
//! under it. Equal signatures mean equal bytes, because equal group indexes
//! mean byte-identical files.
//!
//! Conservative by design. A folder is comparable only when every file under
//! it is in a verified group, and it holds no link or special entry. Hard-linked
//! copies are left out of the groups, so a folder that contains one is never
//! reported. Empty folders are never reported either.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use timberstat_fileops::WorkItem;
use timberstat_filesystem::{EntryKind, NodeId};

use crate::hash::Digest;
use crate::report::{DuplicateGroup, PhysicalReclaim, physical_reclaim};

/// Class for a zero-byte file. Every empty file is identical to every other.
const EMPTY_FILE: u64 = u64::MAX;
/// Class for a subfolder entry, so empty subfolders still take part in matching.
const SUBFOLDER: u64 = u64::MAX - 1;

/// One folder in a duplicate-folder group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFolderMember {
    pub id: NodeId,
    pub path: PathBuf,
    /// Files under this folder, at any depth.
    pub file_count: u64,
    /// Sum of the logical sizes of the files under this folder.
    pub logical: u64,
    /// Sum of the allocated sizes. `None` when any file's allocation is unknown.
    pub physical: Option<u64>,
}

/// Folders whose whole content matches. Every member has the same relative
/// layout and byte-identical files, so the same logical size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFolderGroup {
    /// BLAKE3 of the folder signature, shared by every member.
    pub digest: Digest,
    /// Logical bytes of one copy. Identical across members.
    pub size: u64,
    /// Files in one copy.
    pub file_count: u64,
    /// Sorted by path.
    pub members: Vec<DuplicateFolderMember>,
}

impl DuplicateFolderGroup {
    /// `(count - 1) * size`, logical bytes.
    pub fn reclaimable(&self) -> u64 {
        let extra = (self.members.len() as u64).saturating_sub(1);
        self.size.saturating_mul(extra)
    }

    /// On-disk reclaim for this group. See [`PhysicalReclaim`].
    pub fn physical_reclaim(&self) -> PhysicalReclaim {
        physical_reclaim(self.members.iter().map(|member| member.physical))
    }

    pub fn digest_hex(&self) -> String {
        crate::hash::digest_hex(&self.digest)
    }
}

/// Per-folder running totals, filled in two passes over the items.
struct Folder {
    id: NodeId,
    path: PathBuf,
    file_count: u64,
    logical: u64,
    physical: Option<u64>,
    /// Some file or entry under this folder cannot be matched.
    unmatched: bool,
    /// Relative path and class of every entry, built only for live folders.
    entries: Vec<(Vec<u8>, u64)>,
}

impl Folder {
    /// A folder is live when its whole content is comparable and it has files.
    fn is_live(&self) -> bool {
        !self.unmatched && self.file_count > 0
    }
}

/// Finds duplicate folders among `items` (every attached entry of a scan, as
/// the caller built it) using the verified file `groups` of the same run.
/// `groups` must be the report's final list: a folder's class is the index of
/// its file's group in that list.
pub(crate) fn find_folder_duplicates(
    items: &[WorkItem],
    groups: &[DuplicateGroup],
) -> Vec<DuplicateFolderGroup> {
    let class_of: HashMap<&Path, u64> = groups
        .iter()
        .enumerate()
        .flat_map(|(index, group)| {
            group
                .members
                .iter()
                .map(move |member| (member.path.as_path(), index as u64))
        })
        .collect();

    let mut folders: Vec<Folder> = Vec::new();
    let mut slot_of: HashMap<&Path, usize> = HashMap::new();
    for item in items {
        if item.kind == EntryKind::Directory {
            slot_of.insert(item.path.as_path(), folders.len());
            folders.push(Folder {
                id: item.id,
                path: item.path.clone(),
                file_count: 0,
                logical: 0,
                physical: Some(0),
                unmatched: false,
                entries: Vec::new(),
            });
        }
    }

    // Pass 1: totals and matchability. No strings are built here.
    for item in items {
        for ancestor in item.path.ancestors().skip(1) {
            let Some(&slot) = slot_of.get(ancestor) else {
                continue;
            };
            let folder = &mut folders[slot];
            match item.kind {
                EntryKind::File => {
                    folder.file_count += 1;
                    folder.logical = folder.logical.saturating_add(item.logical);
                    folder.physical = match (folder.physical, item.physical) {
                        (Some(sum), Some(bytes)) => Some(sum.saturating_add(bytes)),
                        _ => None,
                    };
                    if class_for(item, &class_of).is_none() {
                        folder.unmatched = true;
                    }
                }
                EntryKind::Directory => {}
                // Links and special entries have no verified twin, so they
                // keep every folder above them out of the comparison.
                EntryKind::Symlink | EntryKind::Other => folder.unmatched = true,
            }
        }
    }

    // Pass 2: signature entries, only for folders that can still match.
    for item in items {
        let class = match item.kind {
            EntryKind::File => match class_for(item, &class_of) {
                Some(class) => class,
                None => continue,
            },
            EntryKind::Directory => SUBFOLDER,
            EntryKind::Symlink | EntryKind::Other => continue,
        };
        for ancestor in item.path.ancestors().skip(1) {
            let Some(&slot) = slot_of.get(ancestor) else {
                continue;
            };
            let folder = &mut folders[slot];
            if folder.is_live() {
                let rel = item.path.strip_prefix(ancestor).unwrap_or(&item.path);
                folder
                    .entries
                    .push((rel.as_os_str().as_encoded_bytes().to_vec(), class));
            }
        }
    }

    let mut by_digest: BTreeMap<Digest, Vec<usize>> = BTreeMap::new();
    for (slot, folder) in folders.iter_mut().enumerate() {
        if !folder.is_live() {
            continue;
        }
        folder.entries.sort_unstable();
        by_digest
            .entry(signature_digest(&folder.entries))
            .or_default()
            .push(slot);
    }

    let mut out: Vec<DuplicateFolderGroup> = by_digest
        .into_iter()
        .filter(|(_, slots)| slots.len() >= 2)
        .map(|(digest, slots)| {
            let mut members: Vec<DuplicateFolderMember> = slots
                .iter()
                .map(|&slot| {
                    let folder = &folders[slot];
                    DuplicateFolderMember {
                        id: folder.id,
                        path: folder.path.clone(),
                        file_count: folder.file_count,
                        logical: folder.logical,
                        physical: folder.physical,
                    }
                })
                .collect();
            members.sort_by(|a, b| a.path.cmp(&b.path));
            let first = &members[0];
            DuplicateFolderGroup {
                digest,
                size: first.logical,
                file_count: first.file_count,
                members,
            }
        })
        .collect();

    drop_nested(&mut out);
    sort_folder_groups(&mut out);
    out
}

/// Class of a file: its verified group index, or `EMPTY_FILE` for a zero-byte
/// file. `None` when the file is in no verified group.
fn class_for(item: &WorkItem, class_of: &HashMap<&Path, u64>) -> Option<u64> {
    if item.logical == 0 {
        return Some(EMPTY_FILE);
    }
    class_of.get(item.path.as_path()).copied()
}

/// BLAKE3 over the sorted signature. Each entry is its relative path, a zero
/// byte, then its class, so `a` as a file and `a` as a folder cannot collide.
fn signature_digest(entries: &[(Vec<u8>, u64)]) -> Digest {
    let mut hasher = blake3::Hasher::new();
    for (rel, class) in entries {
        hasher.update(rel);
        hasher.update(&[0]);
        hasher.update(&class.to_le_bytes());
    }
    *hasher.finalize().as_bytes()
}

/// Drops a group whose every member sits inside another duplicate folder.
/// That outer group already accounts for the bytes, so keeping this one would
/// count them twice. A group is kept when any member's parent is unmatched.
fn drop_nested(groups: &mut Vec<DuplicateFolderGroup>) {
    let covered: HashSet<PathBuf> = groups
        .iter()
        .flat_map(|group| group.members.iter().map(|member| member.path.clone()))
        .collect();
    groups.retain(|group| {
        !group.members.iter().all(|member| {
            member
                .path
                .parent()
                .is_some_and(|parent| covered.contains(parent))
        })
    });
}

/// Largest reclaim first, then size, then first path. Same order as file groups.
fn sort_folder_groups(groups: &mut [DuplicateFolderGroup]) {
    groups.sort_by(|a, b| {
        (Reverse(a.reclaimable()), Reverse(a.size))
            .cmp(&(Reverse(b.reclaimable()), Reverse(b.size)))
            .then_with(|| a.members[0].path.cmp(&b.members[0].path))
    });
}
