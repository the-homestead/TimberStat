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
}
