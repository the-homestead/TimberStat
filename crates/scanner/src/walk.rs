//! Worker-side directory listing. Workers read directories and hand back plain
//! data; the coordinator in `generic.rs` owns the tree, the hard-link set and the
//! report, so nothing here needs locks.

use std::ffi::OsStr;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use timberstat_filesystem::{FileIdentity, NodeId};

use crate::types::{CancelToken, ScanOptions};

/// Windows storage facts for one regular file, read by the worker that listed its folder so
/// the coordinator never opens files itself.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct PathFacts {
    /// `(volume serial, file index)`: the same value for every hard link to one file.
    pub identity: FileIdentity,
    /// Hard links to the file, including this one.
    pub links: u32,
    /// Bytes allocated on disk for the file.
    pub allocated: u64,
}

/// One directory to list, and the tree node its children will hang from.
pub struct Job {
    pub dir_id: NodeId,
    pub path: PathBuf,
}

/// One entry from a directory listing. `path` is filled for directories, and for a file whose
/// Windows facts failed (so the coordinator can name it in an issue).
pub struct RawEntry {
    pub name: OsString,
    pub path: PathBuf,
    /// Taken without following links, so symlinks report their own metadata.
    pub md: fs::Metadata,
    /// Windows only, for regular files: identity, link count and allocation. Absent elsewhere,
    /// so the unix entry stays as small as it was.
    #[cfg(windows)]
    pub facts: Option<io::Result<PathFacts>>,
}

/// Reads the platform facts a worker can gather without the coordinator. Only regular files
/// are opened; directories, symlinks and special entries are never opened.
#[cfg(windows)]
fn windows_facts(
    md: &fs::Metadata,
    path: impl FnOnce() -> PathBuf,
) -> Option<io::Result<PathFacts>> {
    if !md.is_file() {
        return None;
    }
    Some(
        timberstat_diskprobe::file_facts::file_facts(&path()).map(|facts| PathFacts {
            identity: FileIdentity {
                volume: facts.volume_serial,
                file_id: facts.file_index,
            },
            links: facts.links,
            allocated: facts.allocated,
        }),
    )
}

#[cfg(not(windows))]
fn windows_facts(
    _md: &fs::Metadata,
    _path: impl FnOnce() -> PathBuf,
) -> Option<io::Result<PathFacts>> {
    None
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
    pub dir_path: PathBuf,
    /// Entries dropped by an exclusion; counted so progress matches what was seen.
    pub skipped: u64,
    /// `Err` when the directory itself could not be opened.
    pub items: io::Result<Vec<Item>>,
}

/// Reads one directory. Always returns a `Listing`, even when cancelled, so the
/// coordinator never waits on a result that will not come.
pub fn list_directory(job: Job, options: &ScanOptions, cancel: &CancelToken) -> Listing {
    let Job { dir_id, path } = job;
    if cancel.is_cancelled() {
        return Listing {
            dir_id,
            dir_path: path,
            skipped: 0,
            items: Ok(Vec::new()),
        };
    }
    let listing = match fs::read_dir(&path) {
        Ok(listing) => listing,
        Err(source) => {
            return Listing {
                dir_id,
                dir_path: path,
                skipped: 0,
                items: Err(source),
            };
        }
    };

    let mut items = Vec::new();
    let mut skipped = 0;
    for item in listing {
        let entry = match item {
            Ok(entry) => entry,
            Err(source) => {
                items.push(Item::Failed {
                    path: path.clone(),
                    source,
                });
                continue;
            }
        };
        // Only build the path when an exclusion needs it; most entries never need one.
        if !options.exclude.is_empty() && is_excluded(&entry.path(), &options.exclude) {
            skipped += 1;
            continue;
        }
        if is_skipped_name(&entry.file_name(), &options.skip_names) {
            skipped += 1;
            continue;
        }
        match entry.metadata() {
            Ok(md) => {
                if md.is_file()
                    && is_excluded_extension(&entry.file_name(), &options.exclude_extensions)
                {
                    skipped += 1;
                    continue;
                }
                let facts = windows_facts(&md, || entry.path());
                let facts_failed = matches!(facts, Some(Err(_)));
                let child_path = if md.is_dir() || facts_failed {
                    entry.path()
                } else {
                    PathBuf::new()
                };
                items.push(Item::Entry(RawEntry {
                    name: entry.file_name(),
                    path: child_path,
                    md,
                    #[cfg(windows)]
                    facts,
                }));
            }
            Err(source) => items.push(Item::Failed {
                path: entry.path(),
                source,
            }),
        }
    }
    Listing {
        dir_id,
        dir_path: path,
        skipped,
        items: Ok(items),
    }
}

/// True when `name` is one of the skipped folder names. NTFS names ignore ASCII case.
pub fn is_skipped_name(name: &OsStr, skip: &[OsString]) -> bool {
    let name = name.to_string_lossy();
    skip.iter()
        .any(|skipped| skipped.to_string_lossy().eq_ignore_ascii_case(&name))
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
