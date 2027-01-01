//! The last Fast scan of each drive, kept so the app can reopen it at launch and a later Fast
//! scan can apply only the journal changes since then. One file per drive letter;
//! where paths have none (Linux), one file for the last scan.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use timberstat_filesystem::{FileTree, ScanProvenance};

use crate::ScanStore;

/// Folder under the saved-scans folder. The user's own saved scans are not in it.
const FOLDER: &str = ".incremental";

/// The kept scans under one saved-scans folder.
#[derive(Debug, Clone)]
pub struct LastScans {
    dir: PathBuf,
}

impl LastScans {
    pub fn new(scans_dir: impl AsRef<Path>) -> Self {
        Self {
            dir: scans_dir.as_ref().join(FOLDER),
        }
    }

    /// The file a scan of `root` is kept in: one per drive letter, and a single one for paths
    /// without a letter on systems that have none. `None` when `root` is neither.
    pub fn path(&self, root: &Path) -> Option<PathBuf> {
        let first = root.to_string_lossy().chars().next()?;
        let name = if first.is_ascii_alphabetic() {
            first.to_ascii_uppercase().to_string()
        } else if cfg!(not(windows)) && root.is_absolute() {
            "last".to_string()
        } else {
            return None;
        };
        Some(self.dir.join(format!("{name}.tscan")))
    }

    /// The most recently taken scan that reads back and that `usable` accepts.
    pub fn newest(
        &self,
        usable: impl Fn(&Path, &FileTree) -> bool,
    ) -> Option<(FileTree, ScanProvenance)> {
        if !self.dir.is_dir() {
            return None;
        }
        let store = ScanStore::new(&self.dir);
        let mut kept = store.list().ok()?;
        kept.retain(|scan| scan.error.is_none());
        kept.sort_by_key(|scan| std::cmp::Reverse(scan.provenance.timestamp_unix_secs));
        kept.into_iter().find_map(|scan| {
            let (tree, provenance) = store.load_tree(&scan.id).ok()?;
            usable(&provenance.root, &tree).then_some((tree, provenance))
        })
    }

    /// Deletes every kept scan, including a half-written one.
    pub fn forget(&self) -> io::Result<()> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let path = entry?.path();
            let name = path.file_name().map(|name| name.to_string_lossy());
            if name.is_some_and(|name| name.ends_with(".tscan") || name.ends_with(".tscan.tmp")) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use timberstat_filesystem::{FileTree, Metadata, NewEntry, ScanMethod, ScanProvenance};

    use super::*;

    fn save(last: &LastScans, root: &str, taken: i64) {
        let tree = FileTree::with_root(NewEntry::directory(root.into(), Metadata::default()));
        let provenance = ScanProvenance {
            method: ScanMethod::NtfsMft,
            timestamp_unix_secs: taken,
            root: PathBuf::from(root),
        };
        crate::save_tree_file(
            &last.path(Path::new(root)).unwrap(),
            &provenance,
            None,
            &tree,
        )
        .unwrap();
    }

    fn newest_root(last: &LastScans, usable: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        last.newest(|root, _| usable(root))
            .map(|(_, provenance)| provenance.root)
    }

    #[test]
    fn one_file_per_drive_and_only_for_drive_paths() {
        let last = LastScans::new("scans");
        let path = last.path(Path::new(r"c:\")).unwrap();
        assert_eq!(
            path,
            Path::new("scans").join(".incremental").join("C.tscan")
        );
        // Without drive letters, every folder shares one file.
        let shared =
            cfg!(not(windows)).then(|| Path::new("scans").join(".incremental").join("last.tscan"));
        assert_eq!(last.path(Path::new("/home")), shared);
    }

    #[test]
    fn nothing_saved_means_nothing_to_reopen() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(newest_root(&LastScans::new(dir.path()), |_| true), None);
    }

    #[test]
    fn the_newest_usable_scan_is_reopened() {
        let dir = tempfile::tempdir().unwrap();
        let last = LastScans::new(dir.path());
        save(&last, r"C:\", 100);
        save(&last, r"D:\", 300);
        save(&last, r"E:\", 200);
        assert_eq!(newest_root(&last, |_| true), Some(PathBuf::from(r"D:\")));
        // The drive with the newest scan is unplugged or holds another volume now.
        assert_eq!(
            newest_root(&last, |root| root != Path::new(r"D:\")),
            Some(PathBuf::from(r"E:\"))
        );
    }

    #[test]
    fn a_damaged_file_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let last = LastScans::new(dir.path());
        save(&last, r"C:\", 100);
        std::fs::write(last.path(Path::new(r"D:\")).unwrap(), b"not a scan").unwrap();
        assert_eq!(newest_root(&last, |_| true), Some(PathBuf::from(r"C:\")));
    }

    #[test]
    fn forgetting_deletes_every_kept_scan_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let last = LastScans::new(dir.path());
        save(&last, r"C:\", 100);
        save(&last, r"D:\", 200);
        let half_written = last
            .path(Path::new(r"E:\"))
            .unwrap()
            .with_extension("tscan.tmp");
        std::fs::write(&half_written, b"partial").unwrap();
        let saved_by_user = dir.path().join("mine.tscan");
        std::fs::write(&saved_by_user, b"keep").unwrap();

        last.forget().unwrap();

        assert_eq!(newest_root(&last, |_| true), None);
        assert!(!half_written.exists());
        assert!(saved_by_user.exists());
    }

    #[test]
    fn forgetting_when_nothing_was_kept_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        LastScans::new(dir.path().join("missing")).forget().unwrap();
    }
}
