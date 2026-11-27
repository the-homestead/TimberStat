//! File naming, listing and rendering for scan exports. Plain filesystem and string work with no
//! GUI types, so the desktop shell and the CLI can share it.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use timberstat_filesystem::FileTree;
use timberstat_scan_history::ScanProvenance;

use crate::{ExportError, scan_to_csv, scan_to_json};

/// A scan export format the desktop shell can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// Versioned JSON with provenance. The only format that can be imported again.
    Json,
    /// One CSV row per entry, for spreadsheets.
    Csv,
}

impl ExportFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Csv => "csv",
        }
    }
}

/// Longest root part of a file stem, so a deep root does not make an unwieldy name.
const MAX_ROOT_CHARS: usize = 60;

/// A file-name stem from the scan root and a Unix timestamp, e.g. `C-1795795120` for `C:\`.
/// Characters outside ASCII letters and digits become `_`, and an empty root becomes `scan`.
pub fn export_stem(root: &Path, unix_secs: i64) -> String {
    let safe: String = root
        .display()
        .to_string()
        .chars()
        .take(MAX_ROOT_CHARS)
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let trimmed = safe.trim_matches('_');
    let name = if trimmed.is_empty() { "scan" } else { trimmed };
    format!("{name}-{unix_secs}")
}

/// A path in `dir` named `stem.<ext>` that does not exist yet. A taken name gets `-2`, `-3`, ...
/// so an export never replaces an earlier one.
pub fn free_export_path(dir: &Path, stem: &str, format: ExportFormat) -> io::Result<PathBuf> {
    let extension = format.extension();
    let first = dir.join(format!("{stem}.{extension}"));
    if !first.try_exists()? {
        return Ok(first);
    }
    for number in 2..=1000 {
        let candidate = dir.join(format!("{stem}-{number}.{extension}"));
        if !candidate.try_exists()? {
            return Ok(candidate);
        }
    }
    Err(io::Error::other("no free export file name"))
}

/// The serialized export for `format`. Both formats are complete documents; the caller writes
/// them atomically.
pub fn render_export(
    tree: &FileTree,
    provenance: &ScanProvenance,
    format: ExportFormat,
) -> Result<String, ExportError> {
    match format {
        ExportFormat::Json => scan_to_json(tree, provenance),
        ExportFormat::Csv => scan_to_csv(tree),
    }
}

/// One JSON export found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFile {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    /// Seconds since the Unix epoch, when the file system reports a modification time.
    pub modified_unix_secs: Option<i64>,
}

/// The `.json` files in `dir`, newest first, ties broken by name. A missing folder lists as
/// empty, since nothing has been exported yet.
pub fn list_json_exports(dir: &Path) -> io::Result<Vec<ExportFile>> {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in read {
        let entry = entry?;
        let path = entry.path();
        let is_json = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
        if !is_json {
            continue;
        }
        let metadata = entry.metadata()?;
        if !metadata.is_file() {
            continue;
        }
        let modified_unix_secs = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok());
        files.push(ExportFile {
            name: entry.file_name().to_string_lossy().into_owned(),
            path,
            bytes: metadata.len(),
            modified_unix_secs,
        });
    }
    files.sort_by(|left, right| {
        right
            .modified_unix_secs
            .cmp(&left.modified_unix_secs)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn stem_keeps_letters_and_digits_and_drops_separators() {
        assert_eq!(export_stem(Path::new("C:\\"), 42), "C-42");
        assert_eq!(
            export_stem(Path::new("D:\\Games\\Big Folder"), 7),
            "D__Games_Big_Folder-7"
        );
        assert_eq!(export_stem(Path::new("///"), 9), "scan-9");
    }

    #[test]
    fn stem_length_is_capped() {
        let long = format!("D:\\{}", "x".repeat(200));
        let stem = export_stem(Path::new(&long), 1);
        assert_eq!(stem.len(), MAX_ROOT_CHARS + "-1".len());
    }

    #[test]
    fn free_path_skips_names_that_exist() {
        let dir = tempfile::tempdir().unwrap();
        let first = free_export_path(dir.path(), "C-1", ExportFormat::Json).unwrap();
        assert_eq!(first, dir.path().join("C-1.json"));
        fs::write(&first, "{}").unwrap();
        let second = free_export_path(dir.path(), "C-1", ExportFormat::Json).unwrap();
        assert_eq!(second, dir.path().join("C-1-2.json"));
        let csv = free_export_path(dir.path(), "C-1", ExportFormat::Csv).unwrap();
        assert_eq!(csv, dir.path().join("C-1.csv"));
    }

    #[test]
    fn listing_is_json_only_and_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.json"), "{}").unwrap();
        fs::write(dir.path().join("notes.txt"), "x").unwrap();
        fs::write(dir.path().join("b.JSON"), "[]").unwrap();
        fs::create_dir(dir.path().join("folder.json")).unwrap();

        let files = list_json_exports(dir.path()).unwrap();
        let names: Vec<_> = files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"a.json"));
        assert!(names.contains(&"b.JSON"));
        assert!(files.iter().all(|file| file.modified_unix_secs.is_some()));
    }

    #[test]
    fn a_missing_folder_lists_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("never-created");
        assert!(list_json_exports(&missing).unwrap().is_empty());
    }
}
