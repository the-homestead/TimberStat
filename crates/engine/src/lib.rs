//! The shared engine. Which mode a drive gets, the folder walk, the NTFS file-table read and the
//! duplicate search are decided here. The CLI and the GUI call these functions and only format
//! what they return; neither keeps its own copy of the rules.

pub mod fast;
pub mod large;
pub mod options;
pub mod probe;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use timberstat_core::scan_mode::resolve;
pub use timberstat_core::scan_mode::{ScanKind, ScanModeChoice};
use timberstat_duplicates::{
    DuplicateReport, Options, Progress, file_items, find_duplicates, folder_items,
};
use timberstat_fileops::tree_base;
use timberstat_filesystem::{FileTree, NodeId, ScanMethod, ScanProvenance};
pub use timberstat_ntfs::VolumeSummary;
use timberstat_scanner::{
    CancelToken, FileSystemScanner, GenericScanner, ScanError, ScanOptions, ScanOutput,
    ScanProgress, ScanReport, rescan_subtree, scan_roots,
};

/// True where the NTFS file table can be read at all (Windows only).
pub const FAST_NTFS_AVAILABLE: bool = cfg!(windows);

/// Why a scan did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    Cancelled,
    Failed(String),
}

impl From<ScanError> for EngineError {
    fn from(error: ScanError) -> Self {
        match error {
            ScanError::Cancelled => Self::Cancelled,
            other => Self::Failed(other.to_string()),
        }
    }
}

/// True for a drive root such as `W:`, `W:\` or `W:/`. Only a drive root can be read from the
/// file table, because the table covers the whole volume.
pub fn is_drive_root(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches(['/', '\\']);
    let bytes = trimmed.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// The drive letter of a path, uppercase. `None` when the path has no drive letter.
pub fn drive_letter(path: &Path) -> Option<char> {
    let first = path.to_string_lossy().chars().next()?;
    first
        .is_ascii_alphabetic()
        .then(|| first.to_ascii_uppercase())
}

/// The mode a drive letter is set to. Letters without an override use `Auto`.
pub fn choice_for(modes: &BTreeMap<String, ScanModeChoice>, letter: char) -> ScanModeChoice {
    modes
        .get(&letter.to_ascii_uppercase().to_string())
        .copied()
        .unwrap_or_default()
}

/// The mode a scan of `root` runs with. This is the one place that decides it.
///
/// `known_hdd` is a drive-type answer the caller already has (the GUI caches it for the session).
/// When it is `None` and the choice is `Auto`, the drive is probed now. Only drive roots can use
/// the file table; anything else is walked, whatever the choice says.
pub fn plan(root: &Path, choice: ScanModeChoice, known_hdd: Option<bool>) -> ScanKind {
    let available = FAST_NTFS_AVAILABLE && is_drive_root(root);
    let hdd = match (choice, available) {
        (ScanModeChoice::Auto, true) => known_hdd.unwrap_or_else(|| probe::is_spinning_hdd(root)),
        _ => false,
    };
    resolve(choice, hdd, available)
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

/// A finished scan, whichever mode produced it.
pub struct Scanned {
    pub tree: FileTree,
    pub report: ScanReport,
    pub kind: ScanKind,
    pub root: PathBuf,
}

/// The drive and volume roots this machine can scan.
pub fn volumes() -> std::io::Result<Vec<PathBuf>> {
    use timberstat_scanner::VolumeEnumerator as _;
    timberstat_scanner::SystemVolumes.volumes()
}

/// Walks a folder tree. `options` carries the exclusions (see [`options::scan_options`]) and
/// the pause control; `progress` gets a snapshot as the walk runs.
pub fn scan_walk(
    root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanOutput, EngineError> {
    Ok(GenericScanner.scan(root, options, cancel, progress)?)
}

/// Walks several folders as one tree under a synthetic root. Roots must not overlap.
/// Pause applies to this walker only. See [`timberstat_scanner::scan_roots`].
pub fn scan_walk_roots(
    roots: &[PathBuf],
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanOutput, EngineError> {
    Ok(scan_roots(
        &GenericScanner,
        roots,
        options,
        cancel,
        progress,
    )?)
}

/// Re-walks one directory of a tree from a folder scan and replaces its contents in place.
/// On failure the tree is unchanged. See [`timberstat_scanner::rescan_subtree`].
pub fn refresh_subtree(
    tree: &mut FileTree,
    node: NodeId,
    scan_root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanReport, EngineError> {
    Ok(rescan_subtree(
        &GenericScanner,
        tree,
        node,
        scan_root,
        options,
        cancel,
        progress,
    )?)
}

/// Walks a folder tree like [`scan_walk`], and hands the partly built tree to `snapshot` on
/// the `cadence`. Each snapshot arrives with its totals rolled up.
pub fn scan_walk_live(
    root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
    cadence: timberstat_scanner::Cadence,
    snapshot: &mut dyn FnMut(&mut FileTree),
) -> Result<ScanOutput, EngineError> {
    let hook = timberstat_scanner::LiveHook { cadence, snapshot };
    Ok(timberstat_scanner::scan_live(
        root, options, cancel, progress, hook,
    )?)
}

/// Reads a drive's file table through the elevated helper and returns it as a scan. `root`
/// must be a drive root (see [`is_drive_root`]). Blocks until the helper exits. The result is
/// pruned with `options`, so it leaves out what a walk with the same options would.
pub fn scan_mft(
    root: &Path,
    paths: &fast::FastPaths,
    options: &ScanOptions,
) -> Result<ScanOutput, EngineError> {
    scan_mft_with_summary(root, paths, options).map(|(_, output)| output)
}

/// [`scan_mft`], also returning the volume summary the file-table read produced (record counts
/// and timings), for a front end that shows it.
pub fn scan_mft_with_summary(
    root: &Path,
    paths: &fast::FastPaths,
    options: &ScanOptions,
) -> Result<(VolumeSummary, ScanOutput), EngineError> {
    let volume = fast::raw_volume_name(root)
        .ok_or_else(|| EngineError::Failed("the file table needs a drive letter".to_string()))?;
    let (summary, mut tree) = fast::run_elevated(&volume, paths).map_err(EngineError::Failed)?;
    options::prune_excluded(&mut tree, root, options);
    tree.set_provenance(ScanProvenance::now(ScanMethod::NtfsMft, root));
    let mut report = ScanReport::new();
    report.entries_visited = u64::try_from(tree.attached_ids().count()).unwrap_or(u64::MAX);
    Ok((summary, ScanOutput { tree, report }))
}

/// The reason text kept with a walk that replaced a failed file-table read. `message` is the
/// failure the file-table read reported (consent declined, helper error, and so on).
pub fn fallback_reason(message: &str) -> String {
    format!("file table unavailable: {message}")
}

/// Reads the file table of `root`, and walks the folder when that read fails at run time (consent
/// declined, helper missing or crashed, access denied). The walk's report records the reason and
/// the method it ran with. Cancellation is never turned into a walk.
pub fn scan_mft_or_walk(
    root: &Path,
    paths: &fast::FastPaths,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanOutput, EngineError> {
    scan_or_walk(
        || scan_mft(root, paths, options),
        root,
        options,
        cancel,
        progress,
    )
}

/// The fallback rule behind [`scan_mft_or_walk`], with the file-table read passed in so the rule
/// can be tested without consent prompts.
fn scan_or_walk(
    fast: impl FnOnce() -> Result<ScanOutput, EngineError>,
    root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanOutput, EngineError> {
    match fast() {
        Ok(output) => Ok(output),
        Err(EngineError::Cancelled) => Err(EngineError::Cancelled),
        Err(EngineError::Failed(message)) => {
            let reason = fallback_reason(&message);
            tracing::warn!(%reason, root = %root.display(), "walking the folder instead");
            let mut output = scan_walk(root, options, cancel, progress)?;
            output.report.fallback_reason = Some(reason);
            Ok(output)
        }
    }
}

/// Finds byte-verified duplicates among the files of a scanned tree. `root` is the scanned
/// folder, which the file paths are built from.
pub fn find_duplicates_in(tree: &FileTree, root: &Path, progress: &Progress) -> DuplicateReport {
    let base = tree_base(root);
    let mut items = file_items(tree, &base);
    items.extend(folder_items(tree, &base));
    find_duplicates(&items, &Options::default(), progress)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn only_drive_roots_count_as_drive_roots() {
        assert!(is_drive_root(Path::new("W:")));
        assert!(is_drive_root(Path::new("W:\\")));
        assert!(is_drive_root(Path::new("w:/")));
        assert!(!is_drive_root(Path::new("W:/folder")));
        assert!(!is_drive_root(Path::new("/home/user")));
        assert!(!is_drive_root(Path::new("1:")));
    }

    #[test]
    fn drive_letter_is_uppercase_and_absent_for_plain_paths() {
        assert_eq!(drive_letter(Path::new("w:/x")), Some('W'));
        assert_eq!(drive_letter(Path::new("/x")), None);
    }

    #[test]
    fn choice_lookup_ignores_case_and_defaults_to_auto() {
        let mut modes = BTreeMap::new();
        modes.insert("W".to_string(), ScanModeChoice::Walk);
        assert_eq!(choice_for(&modes, 'w'), ScanModeChoice::Walk);
        assert_eq!(choice_for(&modes, 'C'), ScanModeChoice::Auto);
    }

    #[test]
    fn non_drive_paths_are_always_walked() {
        // Even an explicit Fast choice cannot read a folder from the file table.
        assert_eq!(
            plan(Path::new("/home/user"), ScanModeChoice::Fast, Some(true)),
            ScanKind::Walk
        );
    }

    #[test]
    fn auto_uses_the_file_table_only_for_spinning_drive_roots_where_available() {
        let expected = if FAST_NTFS_AVAILABLE {
            ScanKind::Fast
        } else {
            ScanKind::Walk
        };
        assert_eq!(
            plan(Path::new("W:/"), ScanModeChoice::Auto, Some(true)),
            expected
        );
        assert_eq!(
            plan(Path::new("W:/"), ScanModeChoice::Auto, Some(false)),
            ScanKind::Walk
        );
    }

    fn method_of(output: &ScanOutput) -> Option<ScanMethod> {
        output.tree.provenance().map(|provenance| provenance.method)
    }

    fn fast_output() -> ScanOutput {
        let root = timberstat_filesystem::NewEntry::directory(
            std::ffi::OsString::from("root"),
            timberstat_filesystem::Metadata::default(),
        );
        let mut tree = FileTree::with_root(root);
        tree.set_provenance(ScanProvenance::now(ScanMethod::NtfsMft, Path::new("C:\\")));
        ScanOutput {
            tree,
            report: ScanReport::new(),
        }
    }

    #[test]
    fn failed_file_table_read_walks_the_folder_and_records_why() {
        let dir = std::env::temp_dir().join(format!("timberstat-fallback-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.bin"), vec![0u8; 10]).unwrap();
        let cancel = CancelToken::new();
        let mut progress = |_: ScanProgress| {};

        let output = scan_or_walk(
            || {
                Err(EngineError::Failed(
                    "administrator permission was declined".into(),
                ))
            },
            &dir,
            &ScanOptions::default(),
            &cancel,
            &mut progress,
        )
        .unwrap();

        assert_eq!(method_of(&output), Some(ScanMethod::GenericTraversal));
        assert_eq!(
            output.report.fallback_reason.as_deref(),
            Some("file table unavailable: administrator permission was declined")
        );
        assert!(
            output.report.entries_visited >= 2,
            "walk must read the folder"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn successful_file_table_read_is_kept_without_a_reason() {
        let cancel = CancelToken::new();
        let mut progress = |_: ScanProgress| {};
        let output = scan_or_walk(
            || Ok(fast_output()),
            Path::new("unused"),
            &ScanOptions::default(),
            &cancel,
            &mut progress,
        )
        .unwrap();
        assert_eq!(method_of(&output), Some(ScanMethod::NtfsMft));
        assert_eq!(output.report.fallback_reason, None);
    }

    #[test]
    fn cancelled_file_table_read_is_not_replaced_by_a_walk() {
        let cancel = CancelToken::new();
        let mut progress = |_: ScanProgress| {};
        let result = scan_or_walk(
            || Err(EngineError::Cancelled),
            Path::new("unused"),
            &ScanOptions::default(),
            &cancel,
            &mut progress,
        );
        assert_eq!(result.err(), Some(EngineError::Cancelled));
    }

    #[test]
    fn walk_choice_always_walks() {
        assert_eq!(
            plan(Path::new("W:/"), ScanModeChoice::Walk, Some(true)),
            ScanKind::Walk
        );
    }
}
