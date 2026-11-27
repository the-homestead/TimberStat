//! Per-platform facts for one walked entry: the identity that counts a hard link once, whether
//! the walk enters it, its on-disk charge, and the plain metadata the tree stores.

use std::{
    collections::HashSet,
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

use timberstat_filesystem::{EntryKind, FileIdentity, Metadata};

use crate::{
    types::{ScanOptions, ScanReport},
    walk::PathFacts,
};

/// Per-entry decisions that depend on the platform.
pub(crate) struct Extras {
    pub(crate) identity: Option<FileIdentity>,
    /// This path is a later hard link to a file already charged; its physical size is zero.
    pub(crate) hardlink_duplicate: bool,
    /// Whether to enter this directory.
    pub(crate) descend: bool,
    /// This entry's own physical charge; `None` when the platform could not measure it.
    pub(crate) physical: Option<u64>,
}

#[cfg(unix)]
pub(crate) fn platform_extras(
    md: &fs::Metadata,
    kind: EntryKind,
    _facts: Option<PathFacts>,
    root_device: Option<u64>,
    options: &ScanOptions,
    seen: &mut HashSet<FileIdentity>,
    report: &mut ScanReport,
) -> Extras {
    use std::os::unix::fs::MetadataExt;

    let mut extras = Extras {
        identity: None,
        hardlink_duplicate: false,
        descend: kind == EntryKind::Directory,
        physical: physical_of(md),
    };
    if kind == EntryKind::Directory && !options.cross_mount_points && root_device != Some(md.dev())
    {
        extras.descend = false;
        report.mount_points_skipped += 1;
    }
    // Only multiply-linked files need an identity; single links cannot be double-counted.
    if kind == EntryKind::File && md.nlink() > 1 {
        let identity = FileIdentity {
            volume: md.dev(),
            file_id: md.ino(),
        };
        extras.identity = Some(identity);
        if !seen.insert(identity) {
            extras.hardlink_duplicate = true;
            report.hardlink_duplicates += 1;
        }
    }
    extras
}

#[cfg(not(unix))]
pub(crate) fn platform_extras(
    _md: &fs::Metadata,
    kind: EntryKind,
    facts: Option<PathFacts>,
    _root_device: Option<u64>,
    _options: &ScanOptions,
    seen: &mut HashSet<FileIdentity>,
    report: &mut ScanReport,
) -> Extras {
    let mut extras = Extras {
        identity: None,
        hardlink_duplicate: false,
        descend: kind == EntryKind::Directory,
        // Physical size is unknown unless the worker read the file's facts. Directories,
        // symlinks and special entries hold no file data, so they charge zero, as Unix
        // reports their `st_blocks` for the subtree totals.
        physical: match kind {
            EntryKind::File => None,
            EntryKind::Directory | EntryKind::Symlink | EntryKind::Other => Some(0),
        },
    };
    if let (EntryKind::File, Some(facts)) = (kind, facts) {
        extras.physical = Some(facts.allocated);
        // Only multiply-linked files need an identity; single links cannot be double-counted.
        if facts.links > 1 {
            extras.identity = Some(facts.identity);
            if !seen.insert(facts.identity) {
                extras.hardlink_duplicate = true;
                report.hardlink_duplicates += 1;
            }
        }
    }
    extras
}

#[cfg(unix)]
pub(crate) fn device_of(md: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.dev())
}

#[cfg(not(unix))]
pub(crate) fn device_of(_md: &fs::Metadata) -> Option<u64> {
    None
}

/// Physical bytes allocated on disk, from `st_blocks` (512-byte units).
#[cfg(unix)]
pub(crate) fn physical_of(md: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.blocks().saturating_mul(512))
}

/// A directory's own physical charge on Windows. Directory index allocation is file-system
/// metadata, not file data, so it is charged as zero (documented difference from Unix).
#[cfg(not(unix))]
pub(crate) fn physical_of(_md: &fs::Metadata) -> Option<u64> {
    Some(0)
}

pub(crate) fn metadata_of(md: &fs::Metadata) -> Metadata {
    let mut metadata = Metadata {
        modified_unix_secs: md.modified().ok().and_then(unix_seconds),
        readonly: md.permissions().readonly(),
        unix_mode: None,
        windows_attributes: None,
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.unix_mode = Some(md.permissions().mode());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.windows_attributes = Some(md.file_attributes());
    }
    metadata
}

pub(crate) fn unix_seconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).ok(),
        Err(before) => i64::try_from(before.duration().as_secs())
            .ok()
            .and_then(i64::checked_neg),
    }
}
