//! A folder an elevated helper may write into, held so that it cannot be swapped for a link.
//!
//! The folder belongs to the normal user, so any program of that user can change it while the
//! helper runs. Writing by path alone would let such a program replace the folder with a
//! junction and send an administrator's writes somewhere else. [`HelperFolder`] closes that:
//!
//! - The path is resolved once, and all writes use the resolved path.
//! - A lock file stays open inside the folder. Windows does not rename or remove a folder, or
//!   any folder above it, while a file inside is open, and only an empty folder can be turned
//!   into a junction. So the resolved path keeps meaning the same folder.
//! - Files are only ever created new. A file or link that is already there is never opened.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};

/// A folder held open for an elevated helper. Dropping it releases and removes the lock file.
#[derive(Debug)]
pub struct HelperFolder {
    path: PathBuf,
    lock_name: String,
    /// `None` only while dropping.
    lock: Option<File>,
}

impl HelperFolder {
    /// Resolves and holds `dir`. Fails when it is not a plain folder (a link or junction
    /// included), or when it changed while it was being opened.
    pub fn open(dir: &Path) -> io::Result<Self> {
        require_plain_folder(dir)?;
        let path = fs::canonicalize(dir)?;
        let lock_name = format!(".timberstat-helper-{}.lock", std::process::id());
        let lock = lock_options().open(path.join(&lock_name))?;
        let held = Self {
            path,
            lock_name,
            lock: Some(lock),
        };
        // The lock now pins the path. If it still resolves to itself, nothing was swapped
        // between resolving it and locking it.
        require_plain_folder(&held.path)?;
        if fs::canonicalize(&held.path)? != held.path {
            return Err(refused("the folder changed while it was being opened"));
        }
        Ok(held)
    }

    /// The resolved folder.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The names in the folder, without this helper's own lock file.
    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name != self.lock_name {
                names.push(name);
            }
        }
        Ok(names)
    }

    /// Creates a new file directly in the folder. Fails when anything with that name exists,
    /// and when `name` is more than a plain file name.
    pub fn create(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.child(name)?)
    }

    /// The path of `name` directly in the folder.
    pub fn child(&self, name: &str) -> io::Result<PathBuf> {
        let mut parts = Path::new(name).components();
        match (parts.next(), parts.next()) {
            (Some(Component::Normal(only)), None) if only == name && !name.contains(':') => {
                Ok(self.path.join(name))
            }
            _ => Err(refused("not a plain file name")),
        }
    }
}

impl Drop for HelperFolder {
    fn drop(&mut self) {
        drop(self.lock.take());
        // Windows removed the file when its handle closed.
        #[cfg(not(windows))]
        let _ = fs::remove_file(self.path.join(&self.lock_name));
    }
}

fn refused(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}

fn require_plain_folder(dir: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    #[cfg(windows)]
    let link = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let link = meta.file_type().is_symlink();
    if link || !meta.is_dir() {
        return Err(refused("not a plain folder"));
    }
    Ok(())
}

/// Creates the lock file. On Windows other programs may not delete or rename it, and it goes
/// away with its handle, also when the helper is killed.
fn lock_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const DELETE: u32 = 0x0001_0000;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options
            .access_mode(GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_created_once_and_only_directly_inside() {
        let dir = tempfile::tempdir().unwrap();
        let folder = HelperFolder::open(dir.path()).unwrap();
        assert!(folder.create("a.txt").is_ok());
        assert!(folder.create("a.txt").is_err(), "never opened again");
        for bad in ["", ".", "..", "../a", "sub/a", "/a", "a:stream"] {
            assert!(folder.create(bad).is_err(), "{bad:?}");
        }
        assert_eq!(folder.names().unwrap(), ["a.txt"]);
    }

    #[test]
    fn the_lock_file_goes_away_with_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        drop(HelperFolder::open(dir.path()).unwrap());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_missing_folder_or_a_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(HelperFolder::open(&dir.path().join("missing")).is_err());
        let file = dir.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(HelperFolder::open(&file).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_is_refused_and_its_target_stays_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let (target, link) = (dir.path().join("target"), dir.path().join("link"));
        fs::create_dir(&target).unwrap();
        junction(&link, &target);
        assert!(HelperFolder::open(&link).is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_held_folder_and_its_parent_cannot_be_moved_away() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        let run = parent.join("run");
        fs::create_dir_all(&run).unwrap();
        let folder = HelperFolder::open(&run).unwrap();
        assert!(fs::rename(&run, parent.join("moved")).is_err());
        assert!(fs::rename(&parent, dir.path().join("moved")).is_err());
        assert!(fs::remove_dir_all(&run).is_err());
        assert!(run.is_dir());
        drop(folder);
        assert!(fs::rename(&run, parent.join("moved")).is_ok());
    }

    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}
