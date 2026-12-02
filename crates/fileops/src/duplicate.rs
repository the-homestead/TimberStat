//! Duplicate one entry beside itself under a free name ("report (2).pdf").
//!
//! The copy never replaces anything and has fresh timestamps, as a file manager's
//! duplicate does. A copy that cannot finish is removed again, so no half-made
//! duplicate is left behind.

use std::fs;
use std::path::{Path, PathBuf};

use crate::copy::{CopyTally, copy_entry, remove_tree_on_disk};
use crate::disk::{free_name, is_dir_entry, is_link_like};
use crate::model::{Control, Failure, FailureReason};
use crate::transfer::SkipReason;

/// Copies `src` into the same folder under a free name. Returns the new path.
///
/// Links and reparse points are refused rather than followed or half-copied.
pub fn duplicate_path(src: &Path) -> Result<PathBuf, Vec<Failure>> {
    let meta = fs::symlink_metadata(src).map_err(|error| vec![Failure::from_io(src, &error)])?;
    if is_link_like(&meta) {
        return Err(vec![Failure::new(
            src,
            FailureReason::Other,
            "links are not duplicated",
        )]);
    }
    let parent = src.parent().ok_or_else(|| {
        vec![Failure::new(
            src,
            FailureReason::Other,
            "the entry has no parent folder",
        )]
    })?;
    let name = src.file_name().ok_or_else(|| {
        vec![Failure::new(
            src,
            FailureReason::Other,
            "the entry has no file name",
        )]
    })?;
    let free = free_name(parent, name, is_dir_entry(&meta)).ok_or_else(|| {
        vec![Failure::new(
            src,
            FailureReason::Conflict,
            "no free name found after 9999 tries",
        )]
    })?;
    let target = parent.join(free);

    let control = Control::new();
    let mut tally = CopyTally::default();
    let complete = copy_entry(src, &target, false, &control, &mut tally);
    if complete && tally.failures.is_empty() {
        return Ok(target);
    }

    // Roll back the partial copy. The target is a name this call just chose,
    // so nothing that existed before is touched.
    let mut failures = tally.failures;
    for skip in tally.skipped {
        if skip.reason != SkipReason::CollisionSkipped {
            failures.push(Failure::new(
                &skip.path,
                FailureReason::Other,
                format!("not copied: {:?}", skip.reason),
            ));
        }
    }
    failures.extend(remove_tree_on_disk(&target));
    if failures.is_empty() {
        failures.push(Failure::new(
            src,
            FailureReason::Other,
            "the duplicate could not be completed",
        ));
    }
    Err(failures)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_a_file_beside_the_original_under_a_free_name() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("report.txt");
        fs::write(&src, b"body").unwrap();
        let first = duplicate_path(&src).unwrap();
        assert_eq!(first.file_name().unwrap(), "report (2).txt");
        assert_eq!(fs::read(&first).unwrap(), b"body");
        let second = duplicate_path(&src).unwrap();
        assert_eq!(second.file_name().unwrap(), "report (3).txt");
        assert_eq!(fs::read(&src).unwrap(), b"body");
    }

    #[test]
    fn duplicates_a_folder_with_its_contents() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("photos");
        fs::create_dir_all(src.join("2026")).unwrap();
        fs::write(src.join("2026").join("a.jpg"), b"jpeg").unwrap();
        let copy = duplicate_path(&src).unwrap();
        assert_eq!(copy.file_name().unwrap(), "photos (2)");
        assert_eq!(fs::read(copy.join("2026").join("a.jpg")).unwrap(), b"jpeg");
    }

    #[test]
    fn missing_source_is_reported_and_creates_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let failures = duplicate_path(&tmp.path().join("gone.txt")).unwrap_err();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].reason, FailureReason::NotFound);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_path_without_parent_or_name_is_refused() {
        let root = std::env::temp_dir()
            .ancestors()
            .last()
            .unwrap()
            .to_path_buf();
        let failures = duplicate_path(&root).unwrap_err();
        assert!(failures[0].detail.contains("no parent"), "{failures:?}");

        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("inner")).unwrap();
        let dotdot = tmp.path().join("inner").join("..");
        let failures = duplicate_path(&dotdot).unwrap_err();
        assert!(failures[0].detail.contains("no file name"), "{failures:?}");
    }

    #[cfg(windows)]
    #[test]
    fn a_copy_that_fails_is_rolled_back() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("pack");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("a.txt"), b"a").unwrap();
        fs::write(src.join("b.txt"), b"b").unwrap();
        let _lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(src.join("b.txt"))
            .unwrap();
        let failures = duplicate_path(&src).unwrap_err();
        assert!(!failures.is_empty());
        assert!(
            !tmp.path().join("pack (2)").exists(),
            "partial copy removed"
        );
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_not_duplicated() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        fs::create_dir(&target).unwrap();
        let link = tmp.path().join("junction");
        let made = {
            use std::os::windows::process::CommandExt;
            let mut command = std::process::Command::new("cmd");
            // No console window for the helper.
            command.creation_flags(0x0800_0000);
            command
        }
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .unwrap();
        assert!(made.status.success());
        let failures = duplicate_path(&link).unwrap_err();
        assert!(failures[0].detail.contains("links"));

        // A folder holding a junction is copied without it, then rolled back.
        let holder = tmp.path().join("holder");
        fs::create_dir(&holder).unwrap();
        fs::rename(&link, holder.join("j")).unwrap();
        let failures = duplicate_path(&holder).unwrap_err();
        assert!(failures[0].detail.contains("LinkNotCopied"), "{failures:?}");
        assert!(!tmp.path().join("holder (2)").exists());
        assert!(target.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_duplicated() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("t");
        fs::write(&target, b"t").unwrap();
        let link = tmp.path().join("l");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(
            duplicate_path(&link).unwrap_err()[0]
                .detail
                .contains("links")
        );
    }
}
