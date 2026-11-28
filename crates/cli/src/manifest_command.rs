//! `timberstat-cli manifest create|verify`: checksum manifests in the formats other tools read
//! (`sha256sum`-style, BSD `--tag` style, SFV).

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use serde::Serialize;
use timberstat_hashing::{
    Algorithm, Manifest, ManifestFormat, VerifyStatus, build_manifest, verify_manifest,
};

use crate::{
    args::{help_only, take_value, unicode},
    cancel::Cancellation,
    error::{CliError, CliResult, EXIT_PARTIAL, EXIT_SUCCESS},
    output,
};

pub const HELP: &str = "Checksum manifests\n\n\
Usage:\n\
  timberstat-cli manifest create <folder> [--algorithm A] [--format gnu|bsd|sfv] [--out <file>] [--overwrite]\n\
  timberstat-cli manifest verify <manifest> [--root <folder>] [--algorithm A]\n\n\
Algorithms: crc32, xxh3, md5, sha1, sha256 (default), sha512, blake3.\n\
create lists every regular file under the folder by its relative path. Without --out the\n\
manifest goes to stdout. gnu is the sha256sum layout, bsd is 'SHA256 (file) = digest',\n\
sfv is CRC32 only. The default is sfv for crc32 and gnu otherwise.\n\
verify reads gnu, bsd and sfv manifests. The file extension (.sha256, .md5, .b3, .sfv, ...)\n\
or --algorithm names the algorithm of untagged lines. Paths are checked under --root, or\n\
the manifest's own folder. Absolute paths and paths with .. are refused, not followed.\n\
verify exits 0 when every file matches and 3 when any is missing, changed or unreadable.\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestCommand {
    Help,
    Create {
        root: PathBuf,
        algorithm: Algorithm,
        format: Option<ManifestFormat>,
        out: Option<PathBuf>,
        overwrite: bool,
    },
    Verify {
        manifest: PathBuf,
        root: Option<PathBuf>,
        algorithm: Option<Algorithm>,
    },
}

pub fn parse(args: &[OsString]) -> CliResult<ManifestCommand> {
    let Some(sub) = args.first() else {
        return Err(CliError::usage(
            "manifest requires a subcommand: create or verify",
        ));
    };
    let rest = &args[1..];
    if matches!(sub.to_str(), Some("--help" | "-h" | "help")) || help_only(rest) {
        return Ok(ManifestCommand::Help);
    }
    let mut positional: Vec<PathBuf> = Vec::new();
    let mut algorithm = None;
    let mut format = None;
    let mut out = None;
    let mut root = None;
    let mut overwrite = false;
    let mut index = 0;
    while index < rest.len() {
        let arg = &rest[index];
        if arg == "--algorithm" || arg == "--algo" {
            let value = unicode(take_value(rest, &mut index, "--algorithm")?, "--algorithm")?;
            algorithm = Some(
                value
                    .parse::<Algorithm>()
                    .map_err(|error| CliError::usage(error.to_string()))?,
            );
        } else if arg == "--format" {
            let value = unicode(take_value(rest, &mut index, "--format")?, "--format")?;
            format = Some(match value.as_str() {
                "gnu" | "text" => ManifestFormat::Gnu,
                "bsd" | "tag" => ManifestFormat::Bsd,
                "sfv" => ManifestFormat::Sfv,
                _ => return Err(CliError::usage("--format must be gnu, bsd or sfv")),
            });
        } else if arg == "--out" {
            out = Some(PathBuf::from(take_value(rest, &mut index, "--out")?));
        } else if arg == "--root" {
            root = Some(PathBuf::from(take_value(rest, &mut index, "--root")?));
        } else if arg == "--overwrite" {
            overwrite = true;
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(CliError::usage(format!(
                "unknown option '{}'",
                arg.to_string_lossy()
            )));
        } else {
            positional.push(PathBuf::from(arg));
        }
        index += 1;
    }
    let single = |name: &str| -> CliResult<PathBuf> {
        match positional.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(CliError::usage(format!("manifest {name} requires a path"))),
            _ => Err(CliError::usage(format!(
                "manifest {name} accepts exactly one path"
            ))),
        }
    };
    match sub.to_str() {
        Some("create") => {
            if root.is_some() {
                return Err(CliError::usage("--root is for manifest verify"));
            }
            let algorithm = algorithm.unwrap_or(Algorithm::Sha256);
            if format == Some(ManifestFormat::Sfv) && algorithm != Algorithm::Crc32 {
                return Err(CliError::usage("--format sfv needs --algorithm crc32"));
            }
            Ok(ManifestCommand::Create {
                root: single("create")?,
                algorithm,
                format,
                out,
                overwrite,
            })
        }
        Some("verify") => {
            if out.is_some() || format.is_some() || overwrite {
                return Err(CliError::usage(
                    "manifest verify takes only --root and --algorithm",
                ));
            }
            Ok(ManifestCommand::Verify {
                manifest: single("verify")?,
                root,
                algorithm,
            })
        }
        Some(other) => Err(CliError::usage(format!(
            "unknown manifest subcommand '{other}'"
        ))),
        None => Err(CliError::usage("manifest subcommand must be valid Unicode")),
    }
}

pub fn run(command: &ManifestCommand, cancel: &Cancellation) -> CliResult<u8> {
    cancel.check()?;
    match command {
        ManifestCommand::Help => {
            output::stdout(HELP)?;
            Ok(EXIT_SUCCESS)
        }
        ManifestCommand::Create {
            root,
            algorithm,
            format,
            out,
            overwrite,
        } => create(
            root,
            *algorithm,
            *format,
            out.as_deref(),
            *overwrite,
            cancel,
        ),
        ManifestCommand::Verify {
            manifest,
            root,
            algorithm,
        } => verify(manifest, root.as_deref(), *algorithm, cancel),
    }
}

fn create(
    root: &Path,
    algorithm: Algorithm,
    format: Option<ManifestFormat>,
    out: Option<&Path>,
    overwrite: bool,
    cancel: &Cancellation,
) -> CliResult<u8> {
    if !root.is_dir() {
        return Err(CliError::failure(format!(
            "{} is not a folder",
            root.display()
        )));
    }
    if let Some(out) = out
        && !overwrite
        && out.exists()
    {
        return Err(CliError::failure(format!(
            "{} exists; pass --overwrite to replace it",
            out.display()
        )));
    }
    let format = format.unwrap_or_else(|| ManifestFormat::default_for(algorithm));
    eprintln!(
        "manifest: {} of every file under {}",
        algorithm.label(),
        root.display()
    );
    let built = build_manifest(root, algorithm, out, &cancel.hash_observer());
    if built.cancelled {
        return Err(CliError::cancelled());
    }
    for failure in &built.failures {
        eprintln!(
            "manifest: could not read {}: {}",
            failure.path.display(),
            failure.message
        );
    }
    if !built.failures.is_empty() {
        // A manifest that silently leaves files out would later "verify" a folder it never saw.
        return Err(CliError {
            code: EXIT_PARTIAL,
            message: format!(
                "{} path(s) could not be read; no manifest was written",
                built.failures.len()
            ),
        });
    }
    if built.manifest.entries.is_empty() {
        return Err(CliError::failure(format!(
            "{} holds no files",
            root.display()
        )));
    }
    match out {
        Some(out) => {
            built
                .manifest
                .write(out, format, overwrite)
                .map_err(|error| CliError::failure(error.to_string()))?;
            eprintln!(
                "manifest: wrote {} entries to {}",
                built.manifest.entries.len(),
                out.display()
            );
        }
        None => {
            let text = built
                .manifest
                .render(format)
                .map_err(|error| CliError::failure(error.to_string()))?;
            output::stdout(&text)?;
        }
    }
    Ok(EXIT_SUCCESS)
}

#[derive(Debug, Serialize)]
struct VerifyDocument {
    manifest: String,
    root: String,
    checked: usize,
    ok: usize,
    mismatched: usize,
    missing: usize,
    unreadable: usize,
    refused: usize,
    complete: bool,
    problems: Vec<Problem>,
}

#[derive(Debug, Serialize)]
struct Problem {
    path: String,
    algorithm: &'static str,
    status: &'static str,
    expected: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    actual: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn verify(
    manifest_path: &Path,
    root: Option<&Path>,
    algorithm: Option<Algorithm>,
    cancel: &Cancellation,
) -> CliResult<u8> {
    let manifest = match algorithm {
        Some(algorithm) => std::fs::read_to_string(manifest_path)
            .map_err(|error| {
                CliError::failure(format!(
                    "could not read {}: {error}",
                    manifest_path.display()
                ))
            })
            .and_then(|text| {
                Manifest::parse(&text, Some(algorithm))
                    .map_err(|error| CliError::failure(error.to_string()))
            })?,
        None => {
            Manifest::read(manifest_path).map_err(|error| CliError::failure(error.to_string()))?
        }
    };
    let base = match root {
        Some(root) => root.to_path_buf(),
        None => manifest_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    };
    eprintln!(
        "manifest: verifying {} entries under {}",
        manifest.entries.len(),
        base.display()
    );
    let report = verify_manifest(&manifest, &base, &cancel.hash_observer());
    if report.cancelled {
        return Err(CliError::cancelled());
    }
    let mut problems = Vec::new();
    for entry in &report.entries {
        let (status, actual, error) = match &entry.status {
            VerifyStatus::Ok => continue,
            VerifyStatus::Mismatch { actual } => ("changed", Some(actual.clone()), None),
            VerifyStatus::Missing => ("missing", None, None),
            VerifyStatus::Unreadable(message) => ("unreadable", None, Some(message.clone())),
            VerifyStatus::Rejected => (
                "refused",
                None,
                Some("absolute path or .. is not followed".to_owned()),
            ),
        };
        problems.push(Problem {
            path: entry.entry.path.clone(),
            algorithm: entry.entry.algorithm.id(),
            status,
            expected: entry.entry.digest.clone(),
            actual,
            error,
        });
    }
    let count = |want: fn(&VerifyStatus) -> bool| report.count(want);
    let document = VerifyDocument {
        manifest: output::unicode_path(manifest_path)?,
        root: output::unicode_path(&base)?,
        checked: report.entries.len(),
        ok: count(|s| *s == VerifyStatus::Ok),
        mismatched: count(|s| matches!(s, VerifyStatus::Mismatch { .. })),
        missing: count(|s| *s == VerifyStatus::Missing),
        unreadable: count(|s| matches!(s, VerifyStatus::Unreadable(_))),
        refused: count(|s| *s == VerifyStatus::Rejected),
        complete: true,
        problems,
    };
    output::stdout(&output::json(&document)?)?;
    if report.all_ok() {
        eprintln!("manifest: every file matches");
        Ok(EXIT_SUCCESS)
    } else {
        eprintln!(
            "manifest: {} of {} entries did not verify",
            document.checked - document.ok,
            document.checked
        );
        Ok(EXIT_PARTIAL)
    }
}
