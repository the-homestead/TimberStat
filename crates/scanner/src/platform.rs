//! What `std::fs` metadata says about one entry on this platform: its on-disk charge, its
//! hard-link ID, its file system, and the plain metadata the tree stores. Used by the
//! `std::fs` listing; the Windows bulk listing reads the same facts from its own records.

use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

use timberstat_filesystem::{EntryKind, Metadata};

/// Bytes allocated on disk, from `st_blocks` (512-byte units).
#[cfg(unix)]
pub(crate) fn physical_of(md: &fs::Metadata, _kind: EntryKind) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.blocks().saturating_mul(512))
}

/// `std::fs` on Windows cannot see a file's allocation, so a file's charge is unknown. Folders,
/// links and special entries hold no file data and charge zero.
#[cfg(not(unix))]
pub(crate) fn physical_of(_md: &fs::Metadata, kind: EntryKind) -> Option<u64> {
    (kind != EntryKind::File).then_some(0)
}

/// The inode of a file with more than one link; single links cannot be counted twice.
#[cfg(unix)]
pub(crate) fn file_id_of(md: &fs::Metadata, kind: EntryKind) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    (kind == EntryKind::File && md.nlink() > 1).then(|| md.ino())
}

/// `std::fs` on Windows reports no file ID, so links are counted per path on this route.
#[cfg(not(unix))]
pub(crate) fn file_id_of(_md: &fs::Metadata, _kind: EntryKind) -> Option<u64> {
    None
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
