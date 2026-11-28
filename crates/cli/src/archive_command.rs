//! `timberstat-cli archive ...`: lists, tests and extracts archives through the handlers installed
//! on this host. Data goes to stdout; the whole-command timer goes to stderr from `main`.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use serde::Serialize;
use timberstat_archive::{
    ArchiveError, ArchiveManager, ExtractOptions, OverwritePolicy,
    browse::{clean_path, ratio_label},
};

use crate::{
    archive_args::{ArchiveCommand, ListFormat},
    cancel::Cancellation,
    error::{CliError, CliResult, EXIT_SUCCESS},
    output,
};

pub fn run(command: &ArchiveCommand, cancellation: &Cancellation) -> CliResult<u8> {
    cancellation.check()?;
    match command {
        ArchiveCommand::Help => {
            output::stdout(crate::archive_args::HELP)?;
            Ok(EXIT_SUCCESS)
        }
        ArchiveCommand::Handlers => handlers(),
        ArchiveCommand::List { file, format } => list(file, *format, cancellation),
        ArchiveCommand::Test { file } => test(file, cancellation),
        ArchiveCommand::Extract {
            file,
            to,
            overwrite,
            only,
        } => extract(file, to, *overwrite, only, cancellation),
        ArchiveCommand::Create {
            archive,
            files,
            base,
        } => write(archive, files, base.as_deref(), true, cancellation),
        ArchiveCommand::Add {
            archive,
            files,
            base,
        } => write(archive, files, base.as_deref(), false, cancellation),
    }
}

fn manager() -> ArchiveManager {
    ArchiveManager::new()
}

fn handlers() -> CliResult<u8> {
    let manager = manager();
    let catalog = manager.catalog();
    let mut text = String::new();
    if catalog.handlers().is_empty() {
        text.push_str("no archive handler found on this host\n");
    }
    for handler in catalog.handlers() {
        let _ = writeln!(text, "{}: {}", handler.family.label(), handler.describe());
    }
    for rejected in catalog.rejected() {
        let _ = writeln!(text, "rejected: {rejected}");
    }
    if let Some(missing) = manager.missing_summary() {
        let _ = writeln!(text, "missing: {missing}");
    }
    output::stdout(&text)?;
    Ok(EXIT_SUCCESS)
}

fn require_file(file: &Path) -> CliResult<()> {
    if file.is_file() {
        Ok(())
    } else {
        Err(CliError::failure(format!(
            "no such archive file: {}",
            file.display()
        )))
    }
}

fn failure(error: ArchiveError) -> CliError {
    if let ArchiveError::WouldOverwrite(paths) = &error {
        let mut message =
            format!("{error}; nothing was extracted. Pass --overwrite or --skip-existing:");
        for path in paths.iter().take(10) {
            let _ = write!(message, "\n  {}", path.display());
        }
        if paths.len() > 10 {
            let _ = write!(message, "\n  ... and {} more", paths.len() - 10);
        }
        return CliError::failure(message);
    }
    CliError::failure(error.to_string())
}

fn list(file: &Path, format: ListFormat, cancellation: &Cancellation) -> CliResult<u8> {
    require_file(file)?;
    let listing = manager().list(file).map_err(failure)?;
    cancellation.check()?;
    let contents = match format {
        ListFormat::Text => text_listing(&listing),
        ListFormat::Json => json_listing(&listing)?,
    };
    output::stdout(&contents)?;
    Ok(EXIT_SUCCESS)
}

fn text_listing(listing: &timberstat_archive::ArchiveListing) -> String {
    let mut rows = String::new();
    let mut shown = 0;
    for entry in &listing.entries {
        let size = entry.size.map_or("-".to_owned(), |value| value.to_string());
        let packed = entry
            .packed
            .map_or("-".to_owned(), |value| value.to_string());
        let ratio = ratio_label(entry.packed, entry.size);
        let mut path = match clean_path(&entry.path) {
            Some(clean) => clean,
            None if has_parent_segment(&entry.path) => {
                // An entry that tries to leave the archive is shown as stored, and flagged.
                format!("[unsafe path] {}", entry.path)
            }
            // The archive root (`./`) is not an entry worth a row.
            None => continue,
        };
        shown += 1;
        if entry.directory {
            path.push('/');
        }
        if entry.encrypted {
            path.push_str(" [encrypted]");
        }
        let _ = writeln!(rows, "{size:>14} {packed:>14} {ratio:>6}  {path}");
    }
    let mut text = String::new();
    let _ = writeln!(
        text,
        "{} ({}), {shown} entries",
        listing.path.display(),
        listing.format.label(),
    );
    let _ = writeln!(text, "{:>14} {:>14} {:>6}  path", "size", "packed", "ratio");
    text.push_str(&rows);
    let _ = writeln!(
        text,
        "total original {}, total packed {}",
        listing
            .total_original
            .map_or("-".to_owned(), |value| value.to_string()),
        listing
            .total_compressed
            .map_or("-".to_owned(), |value| value.to_string()),
    );
    text
}

fn has_parent_segment(raw: &str) -> bool {
    raw.replace('\\', "/")
        .split('/')
        .any(|segment| segment == "..")
}

#[derive(Serialize)]
struct JsonEntry<'a> {
    path: &'a str,
    size: Option<u64>,
    packed: Option<u64>,
    directory: bool,
    encrypted: bool,
}

#[derive(Serialize)]
struct JsonListing<'a> {
    archive: String,
    format: &'static str,
    total_original: Option<u64>,
    total_compressed: Option<u64>,
    entries: Vec<JsonEntry<'a>>,
}

fn json_listing(listing: &timberstat_archive::ArchiveListing) -> CliResult<String> {
    let value = JsonListing {
        archive: output::unicode_path(&listing.path)?,
        format: listing.format.label(),
        total_original: listing.total_original,
        total_compressed: listing.total_compressed,
        entries: listing
            .entries
            .iter()
            .map(|entry| JsonEntry {
                path: &entry.path,
                size: entry.size,
                packed: entry.packed,
                directory: entry.directory,
                encrypted: entry.encrypted,
            })
            .collect(),
    };
    output::json(&value)
}

fn test(file: &Path, cancellation: &Cancellation) -> CliResult<u8> {
    require_file(file)?;
    manager().test(file).map_err(failure)?;
    cancellation.check()?;
    output::stdout(&format!(
        "ok: {} passed the handler's test\n",
        file.display()
    ))?;
    Ok(EXIT_SUCCESS)
}

fn extract(
    file: &Path,
    to: &Path,
    overwrite: OverwritePolicy,
    only: &[String],
    cancellation: &Cancellation,
) -> CliResult<u8> {
    require_file(file)?;
    let options = ExtractOptions {
        selection: (!only.is_empty()).then(|| only.to_vec()),
        password: None,
        overwrite,
    };
    let listing = manager()
        .extract_with(file, to, &options)
        .map_err(failure)?;
    cancellation.check()?;
    output::stdout(&format!(
        "extracted {} entries from {} to {}\n",
        listing.entries.len(),
        file.display(),
        to.display()
    ))?;
    Ok(EXIT_SUCCESS)
}

fn write(
    archive: &Path,
    files: &[PathBuf],
    base: Option<&Path>,
    create: bool,
    cancellation: &Cancellation,
) -> CliResult<u8> {
    for file in files {
        if std::fs::symlink_metadata(file).is_err() {
            return Err(CliError::failure(format!(
                "{} does not exist",
                file.display()
            )));
        }
    }
    let manager = manager();
    if create {
        manager.create_in(archive, files, base).map_err(failure)?;
    } else {
        manager.add_in(archive, files, base).map_err(failure)?;
    }
    cancellation.check()?;
    output::stdout(&format!(
        "{} {} item(s) {} {}\n",
        if create { "packed" } else { "added" },
        files.len(),
        if create { "into" } else { "to" },
        archive.display()
    ))?;
    Ok(EXIT_SUCCESS)
}
