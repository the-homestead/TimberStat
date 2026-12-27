use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use std::ffi::OsString;
use timberstat_filesystem::FileTree;
pub use timberstat_filesystem::{ScanMethod, ScanProvenance};

/// Maximum issues kept in a report. Further issues are counted, not stored,
/// so a broken tree cannot exhaust memory.
pub const MAX_RECORDED_ISSUES: usize = 10_000;

/// What the scan does and what it was asked to skip.
/// Windows system folder the scan never enters. It holds volume metadata, not user files.
pub const SKIPPED_SYSTEM_FOLDER: &str = "System Volume Information";
/// Common system/junk folders left out by default when "skip common system folders" is on.
/// Windows matches these names case-insensitively anywhere in the tree.
#[cfg(target_os = "windows")]
pub const COMMON_SKIPPED_FOLDERS: &[&str] = &[
    // System & Recovery
    "System Volume Information",
    "$Recycle.Bin",
    "$WinREAgent",
    "Recovery",
    "Config.Msi",
    "PerfLogs",
    "MSOCache",
    // Hard-linked / Protected OS directories
    "WinSxS",
    "CSC",
];

/// Linux bare folder names skipped anywhere: snapshot folders.
#[cfg(target_os = "linux")]
pub const COMMON_SKIPPED_FOLDERS: &[&str] = &[".snapshots", "timeshift"];

#[cfg(all(not(target_os = "windows"), not(target_os = "linux")))]
pub const COMMON_SKIPPED_FOLDERS: &[&str] = &[];

/// Linux paths skipped only when they are the scan root's own path, not a user folder
/// that happens to share the name (for example `~/project/dev`).
#[cfg(target_os = "linux")]
pub const COMMON_SKIPPED_PATHS: &[&str] = &["/proc", "/sys", "/dev", "/run", "/mnt", "/media"];

#[cfg(not(target_os = "linux"))]
pub const COMMON_SKIPPED_PATHS: &[&str] = &[];

#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Paths to skip entirely, including everything beneath them.
    /// Matching is by whole path components and is case-sensitive.
    pub exclude: Vec<PathBuf>,
    /// Folder names skipped wherever they appear, ignoring ASCII case as NTFS does.
    pub skip_names: Vec<OsString>,
    /// File extensions skipped wherever they appear. Written without the leading dot
    /// (`"tmp"`, not `".tmp"`). Matching ignores ASCII case. Only files are affected:
    /// directories with a matching name are still entered. Excluded files are not
    /// in the tree, so they add nothing to any total.
    pub exclude_extensions: Vec<String>,
    /// Unix only: descend into directories on other filesystems. Off by default.
    pub cross_mount_points: bool,
    /// Leave out hidden and system entries (Windows attributes; dot-names on Unix).
    pub skip_hidden: bool,
    /// Count each hard-linked file once. When off, every link is counted separately and
    /// the per-file identity set is skipped, which is faster on drives with millions of files.
    pub track_hardlinks: bool,
    /// Leave out common Windows system/junk folders and the Windows servicing temp folder
    /// (`Windows\WinSxS\Temp`) under a drive root.
    pub skip_common_folders: bool,
    /// Directory-listing threads. `0` picks a default from the CPU count.
    pub threads: usize,
    /// Pause control shared with the caller. Unpaused by default. See [`PauseToken`].
    pub pause: PauseToken,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            exclude: Vec::new(),
            skip_names: vec![OsString::from(SKIPPED_SYSTEM_FOLDER)],
            exclude_extensions: Vec::new(),
            cross_mount_points: false,
            skip_hidden: false,
            track_hardlinks: true,
            skip_common_folders: true,
            threads: 0,
            pause: PauseToken::new(),
        }
    }
}

/// Pause control for a running scan. Clone freely; all clones share one flag.
///
/// Pausing stops the generic walker from handing out new directories. Listings
/// already in flight finish, and the scan then waits. Resuming continues from the
/// same place. Cancellation still works while paused. The NTFS file-table path
/// runs in an elevated helper process and does not support pause.
#[derive(Debug, Clone, Default)]
pub struct PauseToken {
    state: Arc<(Mutex<bool>, Condvar)>,
}

impl PauseToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pause(&self) {
        let (flag, _) = &*self.state;
        *flag.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    pub fn resume(&self) {
        let (flag, wake) = &*self.state;
        *flag.lock().unwrap_or_else(PoisonError::into_inner) = false;
        wake.notify_all();
    }

    pub fn is_paused(&self) -> bool {
        let (flag, _) = &*self.state;
        *flag.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Blocks for at most `timeout` while paused. Returns early on resume.
    pub(crate) fn wait_while_paused(&self, timeout: Duration) {
        let (flag, wake) = &*self.state;
        let guard = flag.lock().unwrap_or_else(PoisonError::into_inner);
        if *guard {
            let _ = wake
                .wait_timeout(guard, timeout)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl ScanOptions {
    /// Copy with file-extension exclusions stripped of leading dots and lowercased once,
    /// so per-entry checks do not repeat that work for every file.
    pub(crate) fn normalized(&self) -> Self {
        let mut copy = self.clone();
        copy.exclude_extensions = self
            .exclude_extensions
            .iter()
            .map(|ext| ext.trim_start_matches('.').to_ascii_lowercase())
            .collect();
        copy
    }

    /// Number of listing threads to use for this scan.
    ///
    /// Directory listing dominates the cost on large volumes and each call blocks
    /// on the file system, so more threads than cores helps. The default is a
    /// starting point; measure before changing it.
    pub fn worker_count(&self) -> usize {
        if self.threads > 0 {
            return self.threads;
        }
        std::thread::available_parallelism()
            .map_or(8, |cores| cores.get() * 2)
            .clamp(4, 32)
    }
}

/// Cooperative cancellation. Clone freely; all clones share one flag.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }
}

/// Live counters, reported every few thousand entries and once at the end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub entries_visited: u64,
    pub directories_read: u64,
}

/// When a live snapshot of the partly built tree is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    /// On a clock: at most one snapshot per interval, even while no folder completes.
    Interval(std::time::Duration),
    /// When a folder completes, but no sooner than `min_gap` after the previous snapshot.
    OnFolder { min_gap: std::time::Duration },
}

/// One problem the scan worked around without stopping.
#[derive(Debug)]
pub struct ScanIssue {
    pub path: PathBuf,
    pub message: String,
}

/// Run-time diagnostics from a scan. Provenance travels with the tree instead.
#[derive(Debug, Default)]
pub struct ScanReport {
    pub entries_visited: u64,
    pub issues: Vec<ScanIssue>,
    /// Issues beyond [`MAX_RECORDED_ISSUES`], counted but not stored.
    pub dropped_issues: u64,
    /// Later hard links whose physical charge went to an earlier path.
    pub hardlink_duplicates: u64,
    /// Directories on other filesystems that were not entered.
    pub mount_points_skipped: u64,
    /// Why the preferred method could not run and this tree was walked instead. `None` when the
    /// method that was asked for is the one that ran.
    pub fallback_reason: Option<String>,
}

impl ScanReport {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn push_issue(&mut self, path: &Path, source: io::Error) {
        if self.issues.len() < MAX_RECORDED_ISSUES {
            self.issues.push(ScanIssue {
                path: path.to_path_buf(),
                message: source.to_string(),
            });
        } else {
            self.dropped_issues += 1;
        }
    }

    /// Total number of issues, stored and dropped.
    pub fn issue_count(&self) -> u64 {
        self.issues.len() as u64 + self.dropped_issues
    }
}

/// A completed scan: the tree plus its report.
#[derive(Debug)]
pub struct ScanOutput {
    pub tree: FileTree,
    pub report: ScanReport,
}

/// Why a scan produced no tree.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// Cancellation was requested. No partial tree is returned.
    #[error("scan was cancelled; no result was produced")]
    Cancelled,
    #[error("scan root {path} is unavailable: {source}")]
    RootUnavailable {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("scan root {0} is not a directory")]
    RootNotDirectory(PathBuf),
    #[error("internal tree error: {0}")]
    Tree(#[from] timberstat_filesystem::TreeError),
    /// The listing workers exited before the walk finished. The result is unusable.
    #[error("directory workers stopped before the walk finished")]
    WorkersStopped,
    #[error("no scan roots were given")]
    NoRoots,
    /// Two roots are the same folder or one contains the other, so their files would be counted twice.
    #[error("scan roots {0} and {1} overlap; scan the outer folder only")]
    OverlappingRoots(PathBuf, PathBuf),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_token_clones_share_state() {
        let token = CancelToken::new();
        let clone = token.clone();
        assert!(!clone.is_cancelled());
        token.cancel();
        assert!(clone.is_cancelled());
    }

    #[test]
    fn issues_past_the_cap_are_counted_not_stored() {
        let mut report = ScanReport::new();
        for _ in 0..(MAX_RECORDED_ISSUES + 5) {
            report.push_issue(Path::new("x"), io::Error::other("boom"));
        }
        assert_eq!(report.issues.len(), MAX_RECORDED_ISSUES);
        assert_eq!(report.dropped_issues, 5);
        assert_eq!(report.issue_count(), (MAX_RECORDED_ISSUES + 5) as u64);
    }
}
