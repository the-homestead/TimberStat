//! Filesystem scanning for TimberStat.
//!
//! Scanning reads metadata only, never file contents. It never follows symlinks
//! or junctions. Hard links are charged physically once per file identity.
//! Cancellation returns an error and no tree, so an interrupted scan can never
//! be mistaken for a complete one.

mod generic;
mod live;
mod multi;
mod platform;
mod types;
mod volumes;
mod walk;

pub use generic::{GenericScanner, scan_live};
pub use live::LiveHook;
pub use multi::{MERGED_ROOT_NAME, rescan_subtree, scan_roots};
pub use types::{
    COMMON_SKIPPED_FOLDERS, COMMON_SKIPPED_PATHS, Cadence, CancelToken, PauseToken, ScanError,
    ScanIssue, ScanMethod, ScanOptions, ScanOutput, ScanProgress, ScanProvenance, ScanReport,
};
pub use volumes::{SystemVolumes, VolumeEnumerator};

use std::path::Path;

/// A way of producing a [`FileTree`](timberstat_filesystem::FileTree) from a directory.
///
/// [`GenericScanner`] is the portable implementation. The NTFS fast path implements
/// the same trait and reports its own [`ScanMethod`].
pub trait FileSystemScanner {
    fn method(&self) -> ScanMethod;

    /// Scans `root`. `progress` is called periodically from the scanning thread.
    fn scan(
        &self,
        root: &Path,
        options: &ScanOptions,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanOutput, ScanError>;
}

pub use walk::{is_excluded_extension, is_skipped_name};
