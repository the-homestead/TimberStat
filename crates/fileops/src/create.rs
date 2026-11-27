//! Create a new empty folder or file inside an existing folder.
//!
//! Creation never replaces anything. A name that is already taken is a conflict,
//! and the existing entry is left alone.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::disk::free_name;
use crate::model::{Failure, FailureReason};
use crate::rename::validate_name;

/// Creates an empty folder `name` inside `parent`.
pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, Failure> {
    let target = child_of(parent, name)?;
    fs::create_dir(&target).map_err(|error| create_failure(&target, &error))?;
    Ok(target)
}

/// Creates an empty file `name` inside `parent`. Fails if the name is taken.
pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf, Failure> {
    let target = child_of(parent, name)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| create_failure(&target, &error))?;
    Ok(target)
}

/// A name for a new entry in `parent`: `base` when free, otherwise `base (2)`,
/// `base (3)`, ... Keeps the extension on files. `None` after 9999 tries.
pub fn first_free_name(parent: &Path, base: &str, is_dir: bool) -> Option<String> {
    if matches!(
        fs::symlink_metadata(parent.join(base)),
        Err(error) if error.kind() == io::ErrorKind::NotFound
    ) {
        return Some(base.to_owned());
    }
    let free = free_name(parent, OsStr::new(base), is_dir)?;
    free.into_string().ok()
}

/// The path of a new child, after checking the name and that `parent` is a folder.
fn child_of(parent: &Path, name: &str) -> Result<PathBuf, Failure> {
    validate_name(name).map_err(|error| {
        Failure::new(parent, FailureReason::InvalidName, error.to_string())
    })?;
    match fs::metadata(parent) {
        Ok(meta) if meta.is_dir() => Ok(parent.join(name)),
        Ok(_) => Err(Failure::new(
            parent,
            FailureReason::Other,
            "the destination is not a folder",
        )),
        Err(error) => Err(Failure::from_io(parent, &error)),
    }
}

fn create_failure(target: &Path, error: &io::Error) -> Failure {
    if error.kind() == io::ErrorKind::AlreadyExists {
        return Failure::new(
            target,
            FailureReason::Conflict,
            "a file or folder with that name already exists",
        );
    }
    Failure::from_io(target, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_folder_and_refuses_an_existing_name() {
        let tmp = tempfile::tempdir().unwrap();
        let made = create_folder(tmp.path(), "New folder").unwrap();
        assert!(made.is_dir());
        let again = create_folder(tmp.path(), "New folder").unwrap_err();
        assert_eq!(again.reason, FailureReason::Conflict);
    }

    #[test]
    fn creates_an_empty_file_and_never_truncates_one() {
        let tmp = tempfile::tempdir().unwrap();
        let file = create_file(tmp.path(), "notes.txt").unwrap();
        assert_eq!(fs::metadata(&file).unwrap().len(), 0);
        fs::write(&file, b"keep me").unwrap();
        let again = create_file(tmp.path(), "notes.txt").unwrap_err();
        assert_eq!(again.reason, FailureReason::Conflict);
        assert_eq!(fs::read(&file).unwrap(), b"keep me");
    }

    #[test]
    fn invalid_names_and_non_folder_parents_are_refused_before_disk_work() {
        let tmp = tempfile::tempdir().unwrap();
        let bad = create_folder(tmp.path(), "a/b").unwrap_err();
        assert_eq!(bad.reason, FailureReason::InvalidName);
        let file = tmp.path().join("plain.txt");
        fs::write(&file, b"x").unwrap();
        let not_folder = create_folder(&file, "child").unwrap_err();
        assert_eq!(not_folder.reason, FailureReason::Other);
        assert!(!file.join("child").exists());
    }

    #[test]
    fn first_free_name_numbers_a_taken_base() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            first_free_name(tmp.path(), "New folder", true).as_deref(),
            Some("New folder")
        );
        fs::create_dir(tmp.path().join("New folder")).unwrap();
        assert_eq!(
            first_free_name(tmp.path(), "New folder", true).as_deref(),
            Some("New folder (2)")
        );
        fs::write(tmp.path().join("a.txt"), b"").unwrap();
        assert_eq!(
            first_free_name(tmp.path(), "a.txt", false).as_deref(),
            Some("a (2).txt")
        );
    }
}
