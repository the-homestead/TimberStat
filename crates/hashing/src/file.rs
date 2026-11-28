//! Hashing files and folders, several algorithms in one read pass.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use crate::algorithm::{Algorithm, Hasher};

const CHUNK: usize = 1024 * 1024;

/// Cancel and progress hooks for long hashing runs. Both default to no-ops.
pub trait Observer: Sync {
    /// Checked before each 1 MiB chunk.
    fn is_cancelled(&self) -> bool {
        false
    }
    /// Called with the bytes read since the last call.
    fn advance(&self, _bytes: u64) {}
}

impl Observer for () {}

/// One digest of one input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digest {
    pub algorithm: Algorithm,
    pub hex: String,
}

/// Hashes everything `reader` yields with every algorithm in `algorithms`,
/// reading the data once. Returns `None` when cancelled.
pub fn hash_reader(
    mut reader: impl Read,
    algorithms: &[Algorithm],
    observer: &dyn Observer,
) -> io::Result<Option<(u64, Vec<Digest>)>> {
    let mut hashers: Vec<Hasher> = dedup(algorithms).into_iter().map(Hasher::new).collect();
    let mut buffer = vec![0_u8; CHUNK];
    let mut total = 0_u64;
    loop {
        if observer.is_cancelled() {
            return Ok(None);
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        for hasher in &mut hashers {
            hasher.update(&buffer[..read]);
        }
        total += read as u64;
        observer.advance(read as u64);
    }
    let digests = hashers
        .into_iter()
        .map(|hasher| Digest {
            algorithm: hasher.algorithm(),
            hex: hasher.finish_hex(),
        })
        .collect();
    Ok(Some((total, digests)))
}

/// Hashes one file. Returns the bytes read and one digest per algorithm, or
/// `None` when cancelled.
pub fn hash_file(
    path: &Path,
    algorithms: &[Algorithm],
    observer: &dyn Observer,
) -> io::Result<Option<(u64, Vec<Digest>)>> {
    hash_reader(File::open(path)?, algorithms, observer)
}

/// A file found under a folder, by path relative to that folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFile {
    /// Path relative to the folder, `/`-separated.
    pub relative: String,
    pub path: PathBuf,
    pub size: u64,
}

/// A path that could not be listed or read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub path: PathBuf,
    pub message: String,
}

/// Lists the regular files under `root`, sorted by relative path. Symlinks and
/// junctions are not followed. Unlistable folders are reported, not skipped silently.
pub fn list_files(root: &Path) -> (Vec<FolderFile>, Vec<Failure>) {
    let mut files = Vec::new();
    let mut failures = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                failures.push(Failure {
                    path: dir,
                    message: error.to_string(),
                });
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    failures.push(Failure {
                        path: dir.clone(),
                        message: error.to_string(),
                    });
                    continue;
                }
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            // symlink_metadata: never follow links or junctions.
            match fs::symlink_metadata(entry.path()) {
                Ok(meta) if meta.is_dir() && !is_reparse(&meta) => {
                    stack.push((entry.path(), relative));
                }
                Ok(meta) if meta.is_file() => files.push(FolderFile {
                    relative,
                    path: entry.path(),
                    size: meta.len(),
                }),
                Ok(_) => {}
                Err(error) => failures.push(Failure {
                    path: entry.path(),
                    message: error.to_string(),
                }),
            }
        }
    }
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    (files, failures)
}

#[cfg(windows)]
fn is_reparse(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse(_meta: &fs::Metadata) -> bool {
    false
}

fn dedup(algorithms: &[Algorithm]) -> Vec<Algorithm> {
    let mut out: Vec<Algorithm> = Vec::with_capacity(algorithms.len());
    for algorithm in algorithms {
        if !out.contains(algorithm) {
            out.push(*algorithm);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use super::*;
    use crate::algorithm::hash_bytes;

    struct Counting {
        bytes: AtomicU64,
        cancel: AtomicBool,
    }

    impl Observer for Counting {
        fn is_cancelled(&self) -> bool {
            self.cancel.load(Ordering::Relaxed)
        }
        fn advance(&self, bytes: u64) {
            self.bytes.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    #[test]
    fn one_pass_gives_every_digest_and_counts_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("data.bin");
        let data = vec![7_u8; CHUNK * 2 + 5];
        fs::write(&file, &data).unwrap();
        let observer = Counting {
            bytes: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
        };
        let (bytes, digests) = hash_file(&file, &Algorithm::ALL, &observer)
            .unwrap()
            .unwrap();
        assert_eq!(bytes, data.len() as u64);
        assert_eq!(observer.bytes.load(Ordering::Relaxed), data.len() as u64);
        assert_eq!(digests.len(), Algorithm::ALL.len());
        for digest in digests {
            assert_eq!(digest.hex, hash_bytes(digest.algorithm, &data));
        }
    }

    #[test]
    fn cancelled_run_returns_none() {
        let observer = Counting {
            bytes: AtomicU64::new(0),
            cancel: AtomicBool::new(true),
        };
        let result = hash_reader(&b"abc"[..], &[Algorithm::Md5], &observer).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn repeated_algorithms_hash_once() {
        let (_, digests) = hash_reader(&b""[..], &[Algorithm::Md5, Algorithm::Md5], &())
            .unwrap()
            .unwrap();
        assert_eq!(digests.len(), 1);
    }

    #[test]
    fn list_files_is_sorted_and_relative() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("b/c")).unwrap();
        fs::write(temp.path().join("b/c/z.txt"), b"z").unwrap();
        fs::write(temp.path().join("a.txt"), b"a").unwrap();
        fs::write(temp.path().join("b/y.txt"), b"yy").unwrap();
        let (files, failures) = list_files(temp.path());
        assert!(failures.is_empty());
        let names: Vec<&str> = files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(names, ["a.txt", "b/c/z.txt", "b/y.txt"]);
        assert_eq!(files[2].size, 2);
    }
}
