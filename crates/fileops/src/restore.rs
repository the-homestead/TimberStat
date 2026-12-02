//! Recycle Bin restore. Lists what the bin holds and puts selected items back
//! at their original paths.
//!
//! Restore never overwrites. If something already exists at an item's original
//! path, that item is refused with [`FailureReason::Conflict`] and stays in the
//! bin. Each item gets its own restore call, so every failure names its path.
//! Runs on a worker thread, like the delete executor.

use std::fs;
use std::io;
use std::path::PathBuf;

use trash::TrashItem;

use crate::model::{Control, Failure, FailureReason, classify_io};

/// One item in the Recycle Bin, as listed for restore.
#[derive(Debug, Clone)]
pub struct BinItem {
    item: TrashItem,
}

impl BinItem {
    pub fn name(&self) -> &std::ffi::OsStr {
        &self.item.name
    }

    /// Where the item goes back to.
    pub fn original_path(&self) -> PathBuf {
        self.item.original_path()
    }

    /// Seconds since the Unix epoch when the item was sent to the bin.
    pub fn time_deleted(&self) -> i64 {
        self.item.time_deleted
    }

    pub fn trash_item(&self) -> &TrashItem {
        &self.item
    }
}

impl From<TrashItem> for BinItem {
    fn from(item: TrashItem) -> Self {
        Self { item }
    }
}

/// Lists the platform Recycle Bin, sorted by original path.
pub fn list_recycle_bin() -> Result<Vec<BinItem>, trash::Error> {
    let mut items: Vec<BinItem> = trash::os_limited::list()?
        .into_iter()
        .map(BinItem::from)
        .collect();
    items.sort_by_key(BinItem::original_path);
    Ok(items)
}

/// Outcome of one restore run. A report with failures or unattempted items is
/// partial and must never be shown as a success.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// Original paths that were put back.
    pub restored: Vec<PathBuf>,
    pub failures: Vec<Failure>,
    /// Items skipped because cancellation arrived first.
    pub not_attempted: u64,
    pub cancelled: bool,
    pub total: u64,
}

impl RestoreReport {
    /// True only when nothing failed and nothing was left unattempted.
    pub fn is_complete(&self) -> bool {
        self.failures.is_empty() && self.not_attempted == 0
    }

    /// One line for the status bar. Partial runs say so explicitly.
    pub fn summary(&self) -> String {
        if self.is_complete() {
            return format!("Restored {} of {} items.", self.restored.len(), self.total);
        }
        let cancelled = if self.cancelled { ", cancelled" } else { "" };
        format!(
            "Partial: {} of {} items restored, {} failed, {} not attempted{cancelled}.",
            self.restored.len(),
            self.total,
            self.failures.len(),
            self.not_attempted,
        )
    }
}

/// Restores the given bin items with the platform Recycle Bin.
pub fn execute_restore(items: &[BinItem], control: &Control) -> RestoreReport {
    execute_restore_with(items, control, &|item| {
        trash::os_limited::restore_all(std::iter::once(item.clone()))
    })
}

/// Restores the given bin items with an injected restore call. Tests use this
/// to simulate the bin without touching the real one.
pub fn execute_restore_with(
    items: &[BinItem],
    control: &Control,
    restore: &dyn Fn(&TrashItem) -> Result<(), trash::Error>,
) -> RestoreReport {
    let mut report = RestoreReport {
        total: items.len() as u64,
        ..RestoreReport::default()
    };
    control.set_total(items.len() as u64);
    for (index, bin_item) in items.iter().enumerate() {
        if control.is_cancelled() {
            report.not_attempted += (items.len() - index) as u64;
            break;
        }
        match restore_one(bin_item, restore) {
            Ok(path) => report.restored.push(path),
            Err(failure) => report.failures.push(failure),
        }
        control.advance(1);
    }
    report.cancelled = control.is_cancelled();
    report
}

fn restore_one(
    bin_item: &BinItem,
    restore: &dyn Fn(&TrashItem) -> Result<(), trash::Error>,
) -> Result<PathBuf, Failure> {
    let path = bin_item.original_path();
    // Never overwrite. Checked at restore time, so an earlier item in the same
    // run that took this path also makes this one a conflict.
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            return Err(Failure::new(
                &path,
                FailureReason::Conflict,
                "something already exists at the original path; the item stays in the Recycle Bin",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(Failure::from_io(&path, &error)),
    }
    restore(bin_item.trash_item())
        .map(|()| path.clone())
        .map_err(|error| Failure::new(&path, restore_reason(&error), error.to_string()))
}

/// Maps a Recycle Bin restore error. Anything the bin itself rejects is
/// `RecycleBin`, so the caller can say so.
fn restore_reason(error: &trash::Error) -> FailureReason {
    match error {
        trash::Error::RestoreCollision { .. } => FailureReason::Conflict,
        trash::Error::CouldNotAccess { .. } => FailureReason::AccessDenied,
        trash::Error::Os { code, .. } => match classify_io(&io::Error::from_raw_os_error(*code)) {
            FailureReason::Other => FailureReason::RecycleBin,
            reason => reason,
        },
        _ => FailureReason::RecycleBin,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::*;

    fn item(parent: &Path, name: &str) -> BinItem {
        BinItem::from(TrashItem {
            id: OsString::from("id"),
            name: OsString::from(name),
            original_parent: parent.to_path_buf(),
            time_deleted: 42,
        })
    }

    #[test]
    fn a_bin_item_shows_its_name_place_and_time() {
        let entry = item(Path::new("/somewhere"), "a.txt");
        assert_eq!(entry.name(), "a.txt");
        assert_eq!(entry.original_path(), Path::new("/somewhere").join("a.txt"));
        assert_eq!(entry.time_deleted(), 42);
        assert_eq!(entry.trash_item().id, "id");
    }

    #[test]
    fn bin_errors_map_to_reasons() {
        let collision = trash::Error::RestoreCollision {
            path: PathBuf::from("x"),
            remaining_items: Vec::new(),
        };
        assert_eq!(restore_reason(&collision), FailureReason::Conflict);
        let access = trash::Error::CouldNotAccess { target: "x".into() };
        assert_eq!(restore_reason(&access), FailureReason::AccessDenied);
        let os = |code| trash::Error::Os {
            code,
            description: String::new(),
        };
        #[cfg(windows)]
        assert_eq!(restore_reason(&os(5)), FailureReason::AccessDenied);
        #[cfg(unix)]
        assert_eq!(restore_reason(&os(13)), FailureReason::AccessDenied);
        assert_eq!(restore_reason(&os(99_999)), FailureReason::RecycleBin);
        assert_eq!(
            restore_reason(&trash::into_unknown("x")),
            FailureReason::RecycleBin
        );
    }

    #[test]
    fn a_restore_with_nothing_wrong_says_how_many() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = item(tmp.path(), "back.txt");
        let report = execute_restore_with(&[entry], &Control::new(), &|item| {
            fs::write(item.original_path(), b"x").map_err(trash::into_unknown)
        });
        assert_eq!(report.summary(), "Restored 1 of 1 items.");
    }

    #[test]
    fn a_place_that_cannot_be_checked_is_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, b"").unwrap();
        // A parent that is a file: the check fails with something other than "not found"
        // on Unix (ENOTDIR); Windows reports it as not found and then refuses the restore.
        let entry = item(&file, "child");
        let report = execute_restore_with(&[entry], &Control::new(), &|_| {
            Err(trash::into_unknown("refused"))
        });
        assert_eq!(report.failures.len(), 1);
    }

    #[test]
    fn listing_the_bin_is_sorted_by_original_path() {
        // Read only: the real bin is listed, never changed.
        if let Ok(items) = list_recycle_bin() {
            let paths: Vec<_> = items.iter().map(BinItem::original_path).collect();
            let mut sorted = paths.clone();
            sorted.sort();
            assert_eq!(paths, sorted);
        }
    }
}
