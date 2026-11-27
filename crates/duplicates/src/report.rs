//! Result types. A report lists groups and failures; it never says which copy
//! to keep.

use std::cmp::Reverse;
use std::path::PathBuf;

use timberstat_fileops::Failure;
use timberstat_filesystem::NodeId;

use crate::folders::DuplicateFolderGroup;
use crate::hash::{Digest, digest_hex};

/// One file in a duplicate group. `id` points back into the tree so the panel
/// can select it, reveal it, or hand it to the delete preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateMember {
    pub id: NodeId,
    pub path: PathBuf,
    /// On-disk (allocated) bytes of this copy, when the scan recorded them.
    pub physical: Option<u64>,
}

/// Bytes that would be freed on disk if every copy but one were removed.
///
/// The kept copy is not chosen here, so `bytes` keeps the copy with the
/// largest known allocation. That is the smallest possible freed amount, so
/// `bytes` is a lower bound. `complete` is false when any copy's on-disk size
/// is unknown; the figure is then "at least `bytes`".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysicalReclaim {
    pub bytes: u64,
    pub complete: bool,
}

/// Shared on-disk reclaim rule for files and folders. `values` holds each
/// copy's allocation, `None` when unknown.
pub(crate) fn physical_reclaim<I>(values: I) -> PhysicalReclaim
where
    I: IntoIterator<Item = Option<u64>>,
{
    let mut sum = 0u64;
    let mut largest = 0u64;
    let mut complete = true;
    for value in values {
        match value {
            Some(bytes) => {
                sum = sum.saturating_add(bytes);
                largest = largest.max(bytes);
            }
            None => complete = false,
        }
    }
    PhysicalReclaim {
        bytes: sum.saturating_sub(largest),
        complete,
    }
}

/// Byte-verified copies of one file. Every member has the same logical size
/// and identical bytes, and no two members are hard links of each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub size: u64,
    pub digest: Digest,
    /// Sorted by path.
    pub members: Vec<DuplicateMember>,
}

impl DuplicateGroup {
    /// `(count - 1) * size`: the logical bytes that would be freed if every
    /// copy but one were removed. Logical bytes, kept apart from on-disk
    /// accounting; see [`Self::physical_reclaim`].
    pub fn reclaimable(&self) -> u64 {
        let extra = (self.members.len() as u64).saturating_sub(1);
        self.size.saturating_mul(extra)
    }

    /// On-disk reclaim for this group, from each member's allocated size.
    pub fn physical_reclaim(&self) -> PhysicalReclaim {
        physical_reclaim(self.members.iter().map(|member| member.physical))
    }

    pub fn digest_hex(&self) -> String {
        digest_hex(&self.digest)
    }
}

/// How the run ended. A cancelled or failed run carries no groups.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RunStatus {
    #[default]
    Complete,
    Cancelled,
    Failed(String),
}

/// Full output of one run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DuplicateReport {
    pub status: RunStatus,
    /// Sorted by reclaimable bytes, largest first.
    pub groups: Vec<DuplicateGroup>,
    /// Duplicate folders: folders whose whole content matches another folder,
    /// with the same relative paths and byte-identical files. Sorted by
    /// reclaimable bytes. Empty unless folder items were passed to the run.
    /// File groups inside a duplicate folder also appear in `groups`, so the
    /// two totals overlap and must not be added together.
    pub folders: Vec<DuplicateFolderGroup>,
    /// Every file that could not be read or compared. Never silently dropped.
    pub failures: Vec<Failure>,
    /// Hard-linked paths left out because another path to the same object is
    /// already in the candidate set.
    pub hardlinks_skipped: u64,
    /// Files that share a size with at least one other file, after the
    /// minimum-size filter. Singleton sizes are not counted.
    pub files_considered: u64,
}

impl DuplicateReport {
    /// Sum of group reclaimable bytes. Logical bytes, not on-disk bytes.
    pub fn reclaimable_total(&self) -> u64 {
        self.groups
            .iter()
            .fold(0u64, |sum, group| sum.saturating_add(group.reclaimable()))
    }

    /// On-disk reclaim summed over file groups. See [`PhysicalReclaim`].
    pub fn physical_reclaim_total(&self) -> PhysicalReclaim {
        sum_physical(self.groups.iter().map(DuplicateGroup::physical_reclaim))
    }

    /// Sum of duplicate-folder reclaimable bytes. Logical bytes.
    pub fn folder_reclaimable_total(&self) -> u64 {
        self.folders
            .iter()
            .fold(0u64, |sum, group| sum.saturating_add(group.reclaimable()))
    }

    /// On-disk reclaim summed over duplicate folders.
    pub fn folder_physical_reclaim_total(&self) -> PhysicalReclaim {
        sum_physical(
            self.folders
                .iter()
                .map(DuplicateFolderGroup::physical_reclaim),
        )
    }

    /// Number of files that appear in some group.
    pub fn duplicate_file_count(&self) -> usize {
        self.groups.iter().map(|group| group.members.len()).sum()
    }
}

/// Adds per-group on-disk reclaim. The total is complete only if every group is.
fn sum_physical<I>(parts: I) -> PhysicalReclaim
where
    I: Iterator<Item = PhysicalReclaim>,
{
    parts.fold(
        PhysicalReclaim {
            bytes: 0,
            complete: true,
        },
        |total, part| PhysicalReclaim {
            bytes: total.bytes.saturating_add(part.bytes),
            complete: total.complete && part.complete,
        },
    )
}

/// Orders groups by reclaimable bytes, then size, then first path, and sorts
/// each group's members by path. Output is deterministic for the same input.
pub(crate) fn sort_groups(groups: &mut [DuplicateGroup]) {
    for group in groups.iter_mut() {
        group.members.sort_by(|a, b| a.path.cmp(&b.path));
    }
    groups.sort_by(|a, b| {
        (Reverse(a.reclaimable()), Reverse(a.size))
            .cmp(&(Reverse(b.reclaimable()), Reverse(b.size)))
            .then_with(|| a.members[0].path.cmp(&b.members[0].path))
    });
}
