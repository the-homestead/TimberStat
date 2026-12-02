//! Disk-level copy and removal used by copy and by cross-volume move.
//!
//! Copy never overwrites by accident. A file is created with `create_new`, so a
//! file that appears between the check and the write is refused, not replaced.
//! Overwrite writes a staged file first and replaces the target only after the
//! copy finished.

use std::fs::{self, File, FileTimes, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use std::os::macos::fs::FileTimesExt;
#[cfg(windows)]
use std::os::windows::fs::FileTimesExt;

use crate::disk::{is_dir_entry, is_link_like, staging_path};
use crate::model::{Control, Failure, FailureReason};
use crate::transfer::{SkipReason, Skipped};

/// What a copy did, merged into the transfer report by the caller.
#[derive(Debug, Default)]
pub(crate) struct CopyTally {
    pub files: u64,
    pub bytes: u64,
    pub skipped: Vec<Skipped>,
    pub failures: Vec<Failure>,
    /// Give each copied file and folder the source's modified and access times
    /// (and creation time where the platform sets it). Off unless the caller asks.
    pub preserve_times: bool,
}

/// Copies `src` to `dst`. Returns true only when every entry under `src` was copied.
///
/// `overwrite` allows replacing existing files and merging into existing folders.
/// Links and reparse points are skipped and reported, never followed.
pub(crate) fn copy_entry(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    control: &Control,
    tally: &mut CopyTally,
) -> bool {
    if control.is_cancelled() {
        return false;
    }
    let meta = match fs::symlink_metadata(src) {
        Ok(meta) => meta,
        Err(error) => {
            tally.failures.push(Failure::from_io(src, &error));
            return false;
        }
    };
    if is_link_like(&meta) {
        tally.skipped.push(Skipped {
            path: src.to_path_buf(),
            reason: SkipReason::LinkNotCopied,
        });
        return false;
    }
    if is_dir_entry(&meta) {
        return copy_folder(src, dst, overwrite, control, tally);
    }
    if !meta.file_type().is_file() {
        tally.skipped.push(Skipped {
            path: src.to_path_buf(),
            reason: SkipReason::NotRegularFile,
        });
        return false;
    }
    copy_file(src, dst, overwrite, control, tally)
}

fn copy_folder(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    control: &Control,
    tally: &mut CopyTally,
) -> bool {
    match fs::symlink_metadata(dst) {
        Ok(existing) if is_dir_entry(&existing) => {
            if !overwrite {
                tally.skipped.push(Skipped {
                    path: dst.to_path_buf(),
                    reason: SkipReason::CollisionSkipped,
                });
                return false;
            }
        }
        Ok(_) => {
            tally.failures.push(Failure::new(
                dst,
                FailureReason::Conflict,
                "destination exists and is not a folder",
            ));
            return false;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if let Err(error) = fs::create_dir(dst) {
                tally.failures.push(Failure::from_io(dst, &error));
                return false;
            }
        }
        Err(error) => {
            tally.failures.push(Failure::from_io(dst, &error));
            return false;
        }
    }
    let entries = match fs::read_dir(src) {
        Ok(entries) => entries,
        Err(error) => {
            tally.failures.push(Failure::from_io(src, &error));
            return false;
        }
    };
    let mut complete = true;
    for entry in entries {
        match entry {
            Ok(entry) => {
                let child_dst = dst.join(entry.file_name());
                complete &= copy_entry(&entry.path(), &child_dst, overwrite, control, tally);
            }
            Err(error) => {
                tally.failures.push(Failure::from_io(src, &error));
                complete = false;
            }
        }
    }
    // Folder times are set last: writing the children changes the folder's own time.
    if complete
        && tally.preserve_times
        && let Err(error) = copy_dir_times(src, dst)
    {
        tally.failures.push(Failure::from_io(dst, &error));
        complete = false;
    }
    complete
}

fn copy_file(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    control: &Control,
    tally: &mut CopyTally,
) -> bool {
    let existing = match fs::symlink_metadata(dst) {
        Ok(existing) => Some(existing),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            tally.failures.push(Failure::from_io(dst, &error));
            return false;
        }
    };
    let replacing = match existing {
        None => false,
        Some(ref meta) if is_dir_entry(meta) || is_link_like(meta) => {
            tally.failures.push(Failure::new(
                dst,
                FailureReason::Conflict,
                "destination is a folder or link; not replaced",
            ));
            return false;
        }
        Some(_) if !overwrite => {
            tally.skipped.push(Skipped {
                path: dst.to_path_buf(),
                reason: SkipReason::CollisionSkipped,
            });
            return false;
        }
        Some(_) => true,
    };

    let result = if replacing {
        copy_then_replace(src, dst, tally)
    } else {
        copy_file_new(src, dst, tally)
    };
    match result {
        Ok(bytes) => {
            tally.files += 1;
            tally.bytes = tally.bytes.saturating_add(bytes);
            control.advance(1);
            true
        }
        Err(error) => {
            tally.failures.push(Failure::from_io(src, &error));
            false
        }
    }
}

/// Copies into a new file. Fails if the destination already exists.
///
/// Once `dst` is created by this call, any later failure removes it. If that
/// removal fails too, the file stays on disk and a `LeftBehind` failure is
/// added to `tally`. With `tally.preserve_times`, the copy takes the source's times.
fn copy_file_new(src: &Path, dst: &Path, tally: &mut CopyTally) -> io::Result<u64> {
    let mut input = File::open(src)?;
    let meta = input.metadata()?;
    let times = if tally.preserve_times {
        Some(file_times(&meta)?)
    } else {
        None
    };
    // Refusal from `create_new` means `dst` was not created here, so nothing is removed.
    let output = OpenOptions::new().write(true).create_new(true).open(dst)?;
    match fill_new_file(&mut input, output, dst, meta.permissions(), times) {
        Ok(copied) => Ok(copied),
        Err(error) => {
            remove_leftover(dst, tally);
            Err(error)
        }
    }
}

/// Writes the whole input into `output`, sets the times and permissions, then closes
/// the handle. The handle is closed before the caller removes the file, which
/// Windows requires.
fn fill_new_file(
    input: &mut File,
    mut output: File,
    dst: &Path,
    permissions: fs::Permissions,
    times: Option<FileTimes>,
) -> io::Result<u64> {
    let copied = io::copy(input, &mut output)?;
    // Times go on through the open handle, before a read-only permission could block them.
    if let Some(times) = times {
        output.set_times(times)?;
    }
    drop(output);
    fs::set_permissions(dst, permissions)?;
    Ok(copied)
}

/// Stages the copy beside the target, then renames it over the target.
fn copy_then_replace(src: &Path, dst: &Path, tally: &mut CopyTally) -> io::Result<u64> {
    let name = dst.file_name().unwrap_or(dst.as_os_str());
    let staged = staging_path(dst, name);
    // `copy_file_new` removes its own partial staged file on failure.
    let copied = copy_file_new(src, &staged, tally)?;
    if let Err(error) = fs::rename(&staged, dst) {
        remove_leftover(&staged, tally);
        return Err(error);
    }
    Ok(copied)
}

/// The times a copy takes from its source. Modified time is required; access and
/// creation time are copied when the source reports them, since some filesystems
/// do not record access time at all.
fn file_times(meta: &Metadata) -> io::Result<FileTimes> {
    let mut times = FileTimes::new().set_modified(meta.modified()?);
    if let Ok(accessed) = meta.accessed() {
        times = times.set_accessed(accessed);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Ok(created) = meta.created() {
        times = times.set_created(created);
    }
    Ok(times)
}

/// Sets `dst`'s times to `src`'s. Folder times cannot be set through a plain file
/// handle on Windows: the handle needs backup semantics.
fn copy_dir_times(src: &Path, dst: &Path) -> io::Result<()> {
    let times = file_times(&fs::metadata(src)?)?;
    open_dir_for_times(dst)?.set_times(times)
}

#[cfg(windows)]
fn open_dir_for_times(dir: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
}

#[cfg(not(windows))]
fn open_dir_for_times(dir: &Path) -> io::Result<File> {
    File::open(dir)
}

/// Removes a temporary file this module created. A file that is already gone
/// is fine. Any other failure is recorded in `tally`, so the report names the
/// file still on disk.
fn remove_leftover(path: &Path, tally: &mut CopyTally) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tally.failures.push(Failure::new(
            path,
            FailureReason::LeftBehind,
            error.to_string(),
        )),
    }
}

/// Removes everything under `path` from disk, children first. Returns one
/// failure per entry that could not be removed. An empty return means the
/// whole tree is gone.
pub(crate) fn remove_tree_on_disk(path: &Path) -> Vec<Failure> {
    let mut failures = Vec::new();
    // Pre-order walk without recursion, so depth is not limited by the stack.
    let mut order: Vec<(PathBuf, bool)> = Vec::new();
    let mut pending = vec![path.to_path_buf()];
    while let Some(current) = pending.pop() {
        let meta = match fs::symlink_metadata(&current) {
            Ok(meta) => meta,
            Err(error) => {
                failures.push(Failure::from_io(&current, &error));
                continue;
            }
        };
        if is_dir_entry(&meta) {
            order.push((current.clone(), true));
            match fs::read_dir(&current) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(entry) => pending.push(entry.path()),
                            Err(error) => failures.push(Failure::from_io(&current, &error)),
                        }
                    }
                }
                Err(error) => failures.push(Failure::from_io(&current, &error)),
            }
        } else {
            order.push((current, false));
        }
    }
    // Reversed pre-order puts every child before its parent.
    for (entry, is_dir) in order.into_iter().rev() {
        let result = if is_dir {
            fs::remove_dir(&entry)
        } else {
            let meta = fs::symlink_metadata(&entry);
            match meta {
                Ok(meta) if crate::disk::is_link_to_dir(&meta) => fs::remove_dir(&entry),
                _ => fs::remove_file(&entry),
            }
        };
        if let Err(error) = result
            && error.kind() != io::ErrorKind::NotFound
        {
            failures.push(Failure::from_io(&entry, &error));
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftover_already_gone_is_not_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut tally = CopyTally::default();
        remove_leftover(&dir.path().join("never-created.part"), &mut tally);
        assert!(tally.failures.is_empty());
    }

    #[test]
    fn leftover_that_cannot_be_removed_is_reported() {
        // `remove_file` refuses a directory on both Windows and Unix, so this
        // stands in for a staged file the OS will not let us delete.
        let dir = tempfile::tempdir().unwrap();
        let stuck = dir.path().join(".stuck.part");
        fs::create_dir(&stuck).unwrap();
        let mut tally = CopyTally::default();
        remove_leftover(&stuck, &mut tally);
        assert_eq!(tally.failures.len(), 1);
        assert_eq!(tally.failures[0].reason, FailureReason::LeftBehind);
        assert_eq!(tally.failures[0].path, stuck);
        assert!(!tally.failures[0].detail.is_empty());
        assert!(stuck.exists(), "the helper must not remove a directory");
    }

    #[test]
    fn copy_into_new_file_leaves_no_partial_file_on_success() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.bin");
        let dst = dir.path().join("dst.bin");
        fs::write(&src, b"hello").unwrap();
        let mut tally = CopyTally::default();
        assert_eq!(copy_file_new(&src, &dst, &mut tally).unwrap(), 5);
        assert_eq!(fs::read(&dst).unwrap(), b"hello");
        assert!(tally.failures.is_empty());
    }

    #[test]
    fn refused_create_never_removes_the_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.bin");
        let dst = dir.path().join("dst.bin");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"keep me").unwrap();
        let mut tally = CopyTally::default();
        assert!(copy_file_new(&src, &dst, &mut tally).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"keep me");
        assert!(tally.failures.is_empty());
    }

    fn sample_tree(root: &Path) -> PathBuf {
        let src = root.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"aa").unwrap();
        fs::write(src.join("sub").join("b.txt"), b"bbb").unwrap();
        src
    }

    #[test]
    fn a_cancelled_copy_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let src = sample_tree(dir.path());
        let control = Control::new();
        control.cancel();
        let mut tally = CopyTally::default();
        assert!(!copy_entry(
            &src,
            &dir.path().join("dst"),
            false,
            &control,
            &mut tally
        ));
        assert!(!dir.path().join("dst").exists());
    }

    #[test]
    fn a_missing_source_is_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut tally = CopyTally::default();
        let control = Control::new();
        assert!(!copy_entry(
            &dir.path().join("gone"),
            &dir.path().join("dst"),
            false,
            &control,
            &mut tally
        ));
        assert_eq!(tally.failures.len(), 1);
    }

    #[test]
    fn a_folder_copies_with_its_times() {
        let dir = tempfile::tempdir().unwrap();
        let src = sample_tree(dir.path());
        let dst = dir.path().join("dst");
        let control = Control::new();
        let mut tally = CopyTally {
            preserve_times: true,
            ..CopyTally::default()
        };
        assert!(copy_entry(&src, &dst, false, &control, &mut tally));
        assert_eq!(tally.files, 2);
        assert_eq!(tally.bytes, 5);
        assert_eq!(control.done(), 2);
        assert_eq!(fs::read(dst.join("sub").join("b.txt")).unwrap(), b"bbb");
        let want = fs::metadata(src.join("a.txt")).unwrap().modified().unwrap();
        let got = fs::metadata(dst.join("a.txt")).unwrap().modified().unwrap();
        assert_eq!(want, got);
    }

    #[test]
    fn an_existing_folder_is_skipped_without_overwrite_and_merged_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let src = sample_tree(dir.path());
        let dst = dir.path().join("dst");
        fs::create_dir(&dst).unwrap();
        fs::write(dst.join("a.txt"), b"old").unwrap();
        let control = Control::new();

        let mut tally = CopyTally::default();
        assert!(!copy_entry(&src, &dst, false, &control, &mut tally));
        assert_eq!(tally.skipped.len(), 1);
        assert_eq!(tally.skipped[0].reason, SkipReason::CollisionSkipped);

        let mut tally = CopyTally::default();
        assert!(copy_entry(&src, &dst, true, &control, &mut tally));
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"aa");
        assert!(dst.join("sub").join("b.txt").is_file());
    }

    #[test]
    fn a_file_where_a_folder_goes_is_a_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let src = sample_tree(dir.path());
        let dst = dir.path().join("dst");
        fs::write(&dst, b"x").unwrap();
        let mut tally = CopyTally::default();
        assert!(!copy_entry(&src, &dst, true, &Control::new(), &mut tally));
        assert_eq!(tally.failures[0].reason, FailureReason::Conflict);
    }

    #[test]
    fn a_folder_where_a_file_goes_is_a_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.txt");
        fs::write(&src, b"a").unwrap();
        let dst = dir.path().join("dst");
        fs::create_dir(&dst).unwrap();
        let mut tally = CopyTally::default();
        assert!(!copy_entry(&src, &dst, true, &Control::new(), &mut tally));
        assert_eq!(tally.failures[0].reason, FailureReason::Conflict);
    }

    #[test]
    fn an_existing_file_is_skipped_or_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.txt");
        let dst = dir.path().join("b.txt");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        let control = Control::new();

        let mut tally = CopyTally::default();
        assert!(!copy_entry(&src, &dst, false, &control, &mut tally));
        assert_eq!(tally.skipped[0].reason, SkipReason::CollisionSkipped);
        assert_eq!(fs::read(&dst).unwrap(), b"old");

        let mut tally = CopyTally {
            preserve_times: true,
            ..CopyTally::default()
        };
        assert!(copy_entry(&src, &dst, true, &control, &mut tally));
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        let leftovers: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(leftovers.len(), 2, "no staged file stays behind");
    }

    #[test]
    fn a_missing_source_file_fails_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut tally = CopyTally::default();
        let result = copy_file(
            &dir.path().join("gone"),
            &dir.path().join("dst"),
            false,
            &Control::new(),
            &mut tally,
        );
        assert!(!result);
        assert_eq!(tally.failures.len(), 1);
    }

    #[test]
    fn a_staged_copy_that_cannot_land_is_cleaned_up() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.txt");
        fs::write(&src, b"a").unwrap();
        // The target's parent does not exist, so neither staging nor the rename can work.
        let dst = dir.path().join("missing").join("b.txt");
        let mut tally = CopyTally::default();
        assert!(copy_then_replace(&src, &dst, &mut tally).is_err());
        assert!(tally.failures.is_empty());
    }

    #[test]
    fn folder_times_need_the_source() {
        let dir = tempfile::tempdir().unwrap();
        assert!(copy_dir_times(&dir.path().join("gone"), dir.path()).is_err());
        assert!(copy_dir_times(dir.path(), &dir.path().join("gone")).is_err());
    }

    #[test]
    fn a_tree_is_removed_children_first() {
        let dir = tempfile::tempdir().unwrap();
        let src = sample_tree(dir.path());
        assert!(remove_tree_on_disk(&src).is_empty());
        assert!(!src.exists());
        let single = dir.path().join("one.txt");
        fs::write(&single, b"1").unwrap();
        assert!(remove_tree_on_disk(&single).is_empty());
        assert!(!single.exists());
    }

    #[test]
    fn removing_a_missing_tree_reports_it() {
        let dir = tempfile::tempdir().unwrap();
        let failures = remove_tree_on_disk(&dir.path().join("gone"));
        assert_eq!(failures.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_file_is_left_and_reported() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let src = sample_tree(dir.path());
        let _lock = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(src.join("a.txt"))
            .unwrap();
        let failures = remove_tree_on_disk(&src);
        assert!(!failures.is_empty());
        assert!(src.join("a.txt").exists());

        // The same lock makes a copy of that file fail.
        let mut tally = CopyTally::default();
        assert!(!copy_entry(
            &src.join("a.txt"),
            &dir.path().join("copy.txt"),
            false,
            &Control::new(),
            &mut tally
        ));
        assert_eq!(tally.failures.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn links_and_special_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("t.txt");
        fs::write(&target, b"t").unwrap();
        let link = dir.path().join("l");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut tally = CopyTally::default();
        assert!(!copy_entry(
            &link,
            &dir.path().join("x"),
            false,
            &Control::new(),
            &mut tally
        ));
        assert_eq!(tally.skipped[0].reason, SkipReason::LinkNotCopied);
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::create_dir(&target).unwrap();
        let link = dir.path().join("junction");
        let status = {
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
        assert!(status.status.success());
        let mut tally = CopyTally::default();
        assert!(!copy_entry(
            &link,
            &dir.path().join("x"),
            false,
            &Control::new(),
            &mut tally
        ));
        assert_eq!(tally.skipped[0].reason, SkipReason::LinkNotCopied);
        // Removing a tree holding a junction removes the link, never the target.
        let holder = dir.path().join("holder");
        fs::create_dir(&holder).unwrap();
        fs::rename(&link, holder.join("j")).unwrap();
        assert!(remove_tree_on_disk(&holder).is_empty());
        assert!(target.is_dir());
    }
}
