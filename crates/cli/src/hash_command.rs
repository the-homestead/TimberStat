//! `timberstat-cli hash <file|folder> [--algorithm a,b,...]`: digests as JSON on stdout.
//! A file is read once for every algorithm asked for. A folder lists each regular file under it.

use std::{collections::BTreeMap, path::Path};

use serde::Serialize;
use timberstat_hashing::{Algorithm, Digest, hash_file, list_files};

use crate::{
    cancel::Cancellation,
    error::{CliError, CliResult, EXIT_PARTIAL, EXIT_SUCCESS},
    output,
};

#[derive(Debug, Serialize)]
struct FileDocument {
    path: String,
    bytes: u64,
    /// Present when exactly one algorithm was asked for, so older callers keep working.
    #[serde(skip_serializing_if = "Option::is_none")]
    algorithm: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    digests: BTreeMap<&'static str, String>,
}

#[derive(Debug, Serialize)]
struct FolderEntry {
    path: String,
    bytes: u64,
    digests: BTreeMap<&'static str, String>,
}

#[derive(Debug, Serialize)]
struct Failure {
    path: String,
    error: String,
}

#[derive(Debug, Serialize)]
struct FolderDocument {
    root: String,
    algorithms: Vec<&'static str>,
    files: Vec<FolderEntry>,
    failures: Vec<Failure>,
    complete: bool,
}

pub fn run(path: &Path, algorithms: &[Algorithm], cancel: &Cancellation) -> CliResult<u8> {
    cancel.check()?;
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        CliError::failure(format!("could not inspect {}: {error}", path.display()))
    })?;
    let labels: Vec<&str> = algorithms.iter().map(|a| a.label()).collect();
    if let Some(weak) = algorithms.iter().find(|a| a.is_non_cryptographic()) {
        eprintln!(
            "hash: note: {} detects accidental changes only; it does not resist tampering",
            weak.label()
        );
    }
    if metadata.is_dir() {
        return folder(path, algorithms, &labels, cancel);
    }
    if !metadata.is_file() {
        return Err(CliError::failure(format!(
            "{} is not a regular file or folder",
            path.display()
        )));
    }
    eprintln!("hash: {} {}", labels.join(", "), path.display());
    let observer = cancel.hash_observer();
    let (bytes, digests) = hash_file(path, algorithms, &observer)
        .map_err(|error| CliError::failure(format!("could not hash {}: {error}", path.display())))?
        .ok_or_else(CliError::cancelled)?;
    let single = (digests.len() == 1).then(|| digests[0].clone());
    let contents = output::json(&FileDocument {
        path: output::unicode_path(path)?,
        bytes,
        algorithm: single.as_ref().map(|d| d.algorithm.id()),
        digest: single.map(|d| d.hex),
        digests: by_id(digests),
    })?;
    cancel.check()?;
    output::stdout(&contents)?;
    eprintln!("hash: complete");
    Ok(EXIT_SUCCESS)
}

fn folder(
    root: &Path,
    algorithms: &[Algorithm],
    labels: &[&str],
    cancel: &Cancellation,
) -> CliResult<u8> {
    eprintln!(
        "hash: {} every file under {}",
        labels.join(", "),
        root.display()
    );
    let (files, listing_failures) = list_files(root);
    let mut failures: Vec<Failure> = listing_failures
        .into_iter()
        .map(|f| Failure {
            path: f.path.display().to_string(),
            error: f.message,
        })
        .collect();
    let observer = cancel.hash_observer();
    let mut entries = Vec::with_capacity(files.len());
    for file in files {
        match hash_file(&file.path, algorithms, &observer) {
            Ok(Some((bytes, digests))) => entries.push(FolderEntry {
                path: file.relative,
                bytes,
                digests: by_id(digests),
            }),
            Ok(None) => return Err(CliError::cancelled()),
            Err(error) => failures.push(Failure {
                path: file.path.display().to_string(),
                error: error.to_string(),
            }),
        }
    }
    let complete = failures.is_empty();
    let contents = output::json(&FolderDocument {
        root: output::unicode_path(root)?,
        algorithms: algorithms.iter().map(|a| a.id()).collect(),
        files: entries,
        failures,
        complete,
    })?;
    cancel.check()?;
    output::stdout(&contents)?;
    if complete {
        eprintln!("hash: complete");
        Ok(EXIT_SUCCESS)
    } else {
        eprintln!("hash: partial; some paths could not be read (see failures)");
        Ok(EXIT_PARTIAL)
    }
}

fn by_id(digests: Vec<Digest>) -> BTreeMap<&'static str, String> {
    digests
        .into_iter()
        .map(|d| (d.algorithm.id(), d.hex))
        .collect()
}
