//! Worker-side directory listing. Workers read directories and hand back plain
//! data; the coordinator in `generic.rs` owns the tree, the hard-link set and the
//! report, so nothing here needs locks.
//!
//! On Windows a folder is read in bulk (`diskprobe::dir_list`): one handle, batches of
//! entries that already carry on-disk size and file ID, and no file is ever opened. Child
//! folders are opened relative to their parent's handle instead of re-resolving the full
//! path. File systems that cannot answer that listing, and every other platform, use `std::fs`.

use std::ffi::OsStr;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use timberstat_filesystem::{EntryKind, Metadata, NodeId};

use crate::{
    platform::{device_of, file_id_of, metadata_of, physical_of},
    types::{CancelToken, ScanOptions},
};

/// Per-worker scratch for directory listings. On Windows it is the reusable 64 KiB
/// buffer the bulk listing reads into; elsewhere it carries nothing but stays a type
/// of its own so callers do not pass `&mut ()`.
#[cfg(windows)]
pub type ListingBuffer = timberstat_diskprobe::dir_list::ReadBuffer;
#[cfg(not(windows))]
#[derive(Debug)]
pub struct ListingBuffer;

/// A fresh listing buffer for one worker thread.
#[cfg(windows)]
pub fn listing_buffer() -> ListingBuffer {
    timberstat_diskprobe::dir_list::ReadBuffer::new()
}

/// A fresh listing buffer for one worker thread.
#[cfg(not(windows))]
pub fn listing_buffer() -> ListingBuffer {
    ListingBuffer
}

/// An open folder handle (Windows), so child folders can be opened relative to their parent
/// instead of resolving the full path again. Never constructed on other platforms.
#[cfg(windows)]
pub use timberstat_diskprobe::dir_list::DirHandle;
#[cfg(not(windows))]
#[derive(Debug)]
pub enum DirHandle {}

/// One directory to list, and the tree node its children will hang from.
pub struct Job {
    pub dir_id: NodeId,
    /// The folder's own name, so it can open relative to `parent` without a full path.
    pub name: Option<OsString>,
    /// Full path: set for the root and for path-based listings (std fallback, path
    /// exclusions). NTFS folders below a bulk-listed root carry no path at all.
    pub path: Option<PathBuf>,
    /// Open handle of the folder containing this one (Windows). `None` for the scan root.
    pub parent: Option<Arc<DirHandle>>,
}

/// One entry from a directory listing, already reduced to what the tree stores.
pub struct RawEntry {
    pub name: OsString,
    /// Filled only for directories in path-based listings, which the coordinator queues.
    pub path: Option<PathBuf>,
    pub kind: EntryKind,
    pub logical: u64,
    /// Bytes on disk. `None` when the listing could not measure them.
    pub physical: Option<u64>,
    pub metadata: Metadata,
    /// The ID every hard link to this file shares. Set on Windows for every file (the bulk
    /// listing carries no link count), and on Unix for files with more than one link.
    pub file_id: Option<u64>,
    /// The file system this entry lives on (Unix), so the walk can stay on one.
    pub device: Option<u64>,
}

pub enum Item {
    Entry(RawEntry),
    /// An entry, or its metadata, could not be read.
    Failed {
        path: PathBuf,
        source: io::Error,
    },
}

/// Everything read from one directory.
pub struct Listing {
    pub dir_id: NodeId,
    /// Full path when the job carried one; `None` for NTFS folders below the root. The
    /// coordinator rebuilds a path from the tree only when the listing failed.
    pub dir_path: Option<PathBuf>,
    /// Entries dropped by an exclusion; counted so progress matches what was seen.
    pub skipped: u64,
    /// Open handle of the listed folder (Windows), handed to its child jobs so they can open
    /// relative to it. Dropped with the listing when it has no children in flight.
    pub handle: Option<Arc<DirHandle>>,
    /// `Err` when the directory itself could not be opened.
    pub items: io::Result<Vec<Item>>,
    /// How long the worker spent opening and listing this folder, in milliseconds.
    pub list_ms: u64,
}

/// How to reach a folder: by path, or by parent handle + name.
#[derive(Clone, Copy)]
struct Location<'a> {
    dir: Option<&'a Path>,
    /// Windows only: the parent handle and folder name open a child relative to its
    /// parent instead of by path.
    #[cfg_attr(not(windows), allow(dead_code))]
    name: Option<&'a OsStr>,
    #[cfg_attr(not(windows), allow(dead_code))]
    parent: Option<&'a DirHandle>,
}

/// Reads one directory. Always returns a `Listing`, even when cancelled, so the
/// coordinator never waits on a result that will not come.
///
/// `buffer` is per-worker scratch owned by the caller and reused across listings,
/// so a walk does not allocate per folder.
pub fn list_directory(
    job: Job,
    options: &ScanOptions,
    cancel: &CancelToken,
    buffer: &mut ListingBuffer,
) -> Listing {
    let Job {
        dir_id,
        name,
        path,
        parent,
    } = job;
    let mut items = Vec::new();
    let mut skipped = 0;
    let mut handle = None;
    let location = Location {
        dir: path.as_deref(),
        name: name.as_deref(),
        parent: parent.as_deref(),
    };
    let result = if cancel.is_cancelled() {
        Ok(())
    } else {
        list_into(
            location,
            options,
            &mut items,
            &mut skipped,
            buffer,
            &mut handle,
        )
    };
    Listing {
        dir_id,
        dir_path: path,
        skipped,
        handle: if result.is_ok() { handle } else { None },
        items: result.map(|()| items),
        list_ms: 0,
    }
}

/// True when an exclusion drops this entry. `path` is built only when a path exclusion needs it.
/// True for a hidden or system entry. Windows uses the file attributes; Unix treats a
/// leading dot as hidden.
fn hidden_or_system(name: &OsStr, metadata: &timberstat_filesystem::Metadata) -> bool {
    #[cfg(windows)]
    {
        let _ = name;
        metadata
            .windows_attributes
            .is_some_and(|attrs| attrs & 0x6 != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        name.as_encoded_bytes().starts_with(b".")
    }
}

fn excluded(dir: Option<&Path>, name: &OsStr, is_file: bool, options: &ScanOptions) -> bool {
    (dir.is_some_and(|dir| {
        !options.exclude.is_empty() && is_excluded(&dir.join(name), &options.exclude)
    })) || is_skipped_name(name, &options.skip_names)
        || (is_file && extension_excluded(name, &options.exclude_extensions))
}

/// Like [`is_excluded_extension`], for extension lists already normalized by
/// `ScanOptions::normalized`: no leading dots and lowercase.
fn extension_excluded(name: &OsStr, extensions: &[String]) -> bool {
    if extensions.is_empty() {
        return false;
    }
    let Some(ext) = Path::new(name).extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    if ext.bytes().any(|byte| byte.is_ascii_uppercase()) {
        let lower = ext.to_ascii_lowercase();
        extensions.iter().any(|wanted| wanted == &lower)
    } else {
        extensions.iter().any(|wanted| wanted == ext)
    }
}

#[cfg(windows)]
fn list_into(
    location: Location<'_>,
    options: &ScanOptions,
    items: &mut Vec<Item>,
    skipped: &mut u64,
    buffer: &mut ListingBuffer,
    handle_out: &mut Option<Arc<DirHandle>>,
) -> io::Result<()> {
    use timberstat_diskprobe::dir_list::{self, ATTRIBUTE_READONLY};
    let Location { dir, name, parent } = location;

    // A child opens relative to its parent's handle: one name lookup instead of a full-path
    // resolve. The scan root, or a folder whose file system has no bulk listing, opens by path.
    let handle = match parent {
        Some(parent) => {
            let name = name.ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "folder job has no name")
            })?;
            dir_list::open_child(parent, name)?
        }
        None => {
            let dir = dir.ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "folder job has no path")
            })?;
            dir_list::open_root(dir)?
        }
    };
    let mut has_child_dir = false;
    let bulk = dir_list::read_dir_handle(&handle, buffer, |entry| {
        let kind = if entry.is_link() {
            EntryKind::Symlink
        } else if entry.is_dir() {
            EntryKind::Directory
        } else {
            EntryKind::File
        };
        if options.skip_hidden && entry.attributes & 0x6 != 0 {
            *skipped += 1;
            return;
        }
        if excluded(dir, &entry.name, kind == EntryKind::File, options) {
            *skipped += 1;
            return;
        }
        if kind == EntryKind::Directory {
            has_child_dir = true;
        }
        let is_file = kind == EntryKind::File;
        items.push(Item::Entry(RawEntry {
            // NTFS folders below the root open by parent handle + name, so only a path
            // exclusion (or a path-based listing) needs a full path built here.
            path: if kind == EntryKind::Directory && !options.exclude.is_empty() {
                dir.map(|dir| dir.join(&entry.name))
            } else {
                None
            },
            kind,
            logical: if is_file { entry.size } else { 0 },
            // Folders and links hold no file data of their own.
            physical: Some(if is_file { entry.allocated } else { 0 }),
            metadata: Metadata {
                modified_unix_secs: entry.modified_unix_secs,
                readonly: entry.attributes & ATTRIBUTE_READONLY != 0,
                unix_mode: None,
                windows_attributes: Some(entry.attributes),
            },
            file_id: is_file.then_some(entry.file_id),
            device: None,
            name: entry.name,
        }));
    });
    match bulk {
        Ok(()) => {
            // Only a folder with child directories passes its handle on. A leaf closes its
            // handle here on the worker thread: closing on the single coordinator thread
            // would serialize a kernel call per folder.
            if has_child_dir {
                *handle_out = Some(Arc::new(handle));
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            // File systems without the bulk listing (FAT, exFAT) fall back to `std::fs`.
            // No handle is kept, so folders beneath open by path rather than relative.
            let Some(dir) = dir else {
                // A pathless job only exists below a bulk-listed folder on the same
                // file system, so this is not reachable on a supported volume.
                return Err(error);
            };
            list_std(dir, options, items, skipped)
        }
        Err(error) => Err(error),
    }
}

#[cfg(not(windows))]
fn list_into(
    location: Location<'_>,
    options: &ScanOptions,
    items: &mut Vec<Item>,
    skipped: &mut u64,
    _buffer: &mut ListingBuffer,
    _handle_out: &mut Option<Arc<DirHandle>>,
) -> io::Result<()> {
    let dir = location
        .dir
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "folder job has no path"))?;
    list_std(dir, options, items, skipped)
}

/// Lists `dir` through `std::fs`: every entry on Unix, and on Windows the file systems the
/// bulk listing does not support.
fn list_std(
    dir: &Path,
    options: &ScanOptions,
    items: &mut Vec<Item>,
    skipped: &mut u64,
) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        let entry = match item {
            Ok(entry) => entry,
            Err(source) => {
                items.push(Item::Failed {
                    path: dir.to_path_buf(),
                    source,
                });
                continue;
            }
        };
        let name = entry.file_name();
        let md = match entry.metadata() {
            Ok(md) => md,
            Err(source) => {
                items.push(Item::Failed {
                    path: entry.path(),
                    source,
                });
                continue;
            }
        };
        let file_type = md.file_type();
        let kind = if file_type.is_symlink() {
            EntryKind::Symlink
        } else if file_type.is_dir() {
            EntryKind::Directory
        } else if file_type.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };
        let metadata = metadata_of(&md);
        if options.skip_hidden && hidden_or_system(&name, &metadata) {
            *skipped += 1;
            continue;
        }
        if excluded(Some(dir), &name, kind == EntryKind::File, options) {
            *skipped += 1;
            continue;
        }
        items.push(Item::Entry(RawEntry {
            path: if kind == EntryKind::Directory {
                Some(entry.path())
            } else {
                None
            },
            kind,
            // A symlink's own length is its target path, not file data, so it adds nothing.
            logical: if kind == EntryKind::File { md.len() } else { 0 },
            physical: physical_of(&md, kind),
            metadata,
            file_id: file_id_of(&md, kind),
            device: device_of(&md),
            name,
        }));
    }
    Ok(())
}

/// True when `name` is one of the skipped folder names. NTFS names ignore ASCII case.
pub fn is_skipped_name(name: &OsStr, skip: &[OsString]) -> bool {
    skip.iter()
        .any(|skipped| skipped.as_os_str().eq_ignore_ascii_case(name))
}

fn is_excluded(path: &Path, exclude: &[PathBuf]) -> bool {
    exclude.iter().any(|prefix| path.starts_with(prefix))
}

/// True when the file's extension is in `extensions`. Extensions are compared
/// without their leading dot and ignoring ASCII case. A name with no extension,
/// such as `.bashrc`, never matches.
pub fn is_excluded_extension(name: &OsStr, extensions: &[String]) -> bool {
    if extensions.is_empty() {
        return false;
    }
    let Some(ext) = Path::new(name).extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    extensions
        .iter()
        .any(|wanted| wanted.trim_start_matches('.').eq_ignore_ascii_case(ext))
}

#[cfg(test)]
mod extension_tests {
    use super::*;

    #[test]
    fn extension_match_ignores_case_and_leading_dot() {
        let list = vec!["tmp".to_string(), ".LOG".to_string()];
        assert!(is_excluded_extension(OsStr::new("a.TMP"), &list));
        assert!(is_excluded_extension(OsStr::new("run.log"), &list));
        assert!(!is_excluded_extension(OsStr::new("a.txt"), &list));
        // Only the last extension counts: `x.tmp.bak` is a `.bak` file.
        assert!(!is_excluded_extension(OsStr::new("x.tmp.bak"), &list));
        assert!(!is_excluded_extension(OsStr::new(".tmp"), &list));
        assert!(!is_excluded_extension(OsStr::new("a.tmp"), &[]));
    }
}

#[cfg(test)]
mod skip_tests {
    use std::ffi::OsString;

    use super::*;
    use crate::types::{SKIPPED_SYSTEM_FOLDER, ScanOptions};

    #[test]
    fn system_volume_information_is_skipped_by_default_ignoring_case() {
        let skip = ScanOptions::default().skip_names;
        assert!(is_skipped_name(OsStr::new(SKIPPED_SYSTEM_FOLDER), &skip));
        assert!(is_skipped_name(
            OsStr::new("system volume information"),
            &skip
        ));
        assert!(!is_skipped_name(OsStr::new("Documents"), &skip));
        assert!(!is_skipped_name(OsStr::new("System"), &skip));
    }

    #[test]
    fn empty_skip_list_skips_nothing() {
        let none: Vec<OsString> = Vec::new();
        assert!(!is_skipped_name(OsStr::new(SKIPPED_SYSTEM_FOLDER), &none));
    }
}
