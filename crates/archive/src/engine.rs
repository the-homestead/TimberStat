//! Public manager: detection + execution + parsing wired together.
//!
//! Nothing here uses shell strings: [`crate::runner::run`] receives the argv
//! produced by [`crate::ops::build`], every time.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use timberstat_fileops::Control;

use crate::error::{ArchiveError, ArchiveResult};
use crate::format::ArchiveFormat;
use crate::handler::{HandlerCatalog, HandlerFamily, HandlerSpec};
use crate::links::check_links;
use crate::ops::{CommandSpec, Op, build};
use crate::parse::{
    ParsedEntry, ParsedListing, parse_7z, parse_stream_listing, parse_tar_verbose, parse_unzip,
    parse_xz_robot,
};
use crate::runner::{ProcessOutcome, RunOptions, run};

const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const TEST_TIMEOUT: Duration = Duration::from_secs(120);
/// A last resort against a handler that hangs. Large archives legitimately take hours, and the
/// caller can stop a run sooner through [`ArchiveManager::with_control`].
const WORK_TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);

/// A parsed archive listing produced by a handler.
#[derive(Debug, Clone)]
pub struct ArchiveListing {
    pub format: ArchiveFormat,
    pub path: PathBuf,
    pub entries: Vec<crate::parse::ParsedEntry>,
    pub total_original: Option<u64>,
    pub total_compressed: Option<u64>,
}

/// What extraction does when a file it would write already exists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OverwritePolicy {
    /// Write nothing and return [`ArchiveError::WouldOverwrite`] with the files
    /// in the way, so the caller can ask. The default: nothing is replaced unasked.
    #[default]
    Ask,
    /// Replace the existing files.
    Overwrite,
    /// Extract only the entries whose target is free; keep the existing files.
    Skip,
}

/// Options for one extraction.
#[derive(Clone, Default)]
pub struct ExtractOptions {
    /// Entries to extract, named exactly as the listing shows them.
    /// `None` extracts everything.
    pub selection: Option<Vec<String>>,
    /// Password for encrypted entries. Only 7-Zip accepts one; it is sent on
    /// the handler's stdin, never on the command line.
    pub password: Option<String>,
    /// What to do about files that already exist in the destination.
    pub overwrite: OverwritePolicy,
}

pub struct ArchiveManager {
    catalog: HandlerCatalog,
    control: Option<Arc<Control>>,
}

impl Default for ArchiveManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchiveManager {
    /// Detect all handlers present on this host.
    pub fn new() -> Self {
        Self::with_catalog(HandlerCatalog::detect())
    }

    pub fn with_catalog(catalog: HandlerCatalog) -> Self {
        Self {
            catalog,
            control: None,
        }
    }

    /// Pin reads and creates to one handler family id (e.g. `"sevenzip"`).
    /// `None` restores automatic choice. Preference is strict: when the pinned
    /// handler cannot serve a format, operations fail with
    /// [`ArchiveError::PreferredHandlerMissing`] instead of using another program.
    pub fn with_preferred(self, id: Option<&str>) -> ArchiveResult<Self> {
        let preferred = match id {
            None => None,
            Some(id) => {
                let family = HandlerFamily::from_id(id)
                    .ok_or_else(|| ArchiveError::UnknownHandler(id.to_owned()))?;
                Some(family.id())
            }
        };
        Ok(Self {
            catalog: self.catalog.with_preferred(preferred),
            control: self.control,
        })
    }

    /// Stops the running handler, with [`ArchiveError::Cancelled`], once `control` is cancelled.
    /// Adding to an existing archive is not stopped: some handlers rewrite it in place, and
    /// killing one halfway would leave it damaged.
    pub fn with_control(mut self, control: Arc<Control>) -> Self {
        self.control = Some(control);
        self
    }

    pub fn catalog(&self) -> &HandlerCatalog {
        &self.catalog
    }

    /// Formats that lack any usable handler on this host.
    pub fn missing_summary(&self) -> Option<String> {
        self.catalog.missing_summary()
    }

    pub fn missing_message(&self, format: ArchiveFormat) -> Option<String> {
        self.catalog.missing_message(format)
    }

    fn preferred_error(&self) -> ArchiveError {
        ArchiveError::PreferredHandlerMissing(
            self.catalog.preferred().unwrap_or_default().to_owned(),
        )
    }

    fn read_handler(&self, format: ArchiveFormat) -> ArchiveResult<&HandlerSpec> {
        if self.catalog.preferred_is_missing(format, false) {
            return Err(self.preferred_error());
        }
        self.catalog.read_handler(format).ok_or_else(|| {
            ArchiveError::NoHandler(self.catalog.missing_message(format).unwrap_or_default())
        })
    }

    fn create_handler(&self, format: ArchiveFormat) -> ArchiveResult<&HandlerSpec> {
        if self.catalog.preferred_is_missing(format, true) {
            return Err(self.preferred_error());
        }
        self.catalog.create_handler(format).ok_or_else(|| {
            ArchiveError::NoHandler(self.catalog.missing_message(format).unwrap_or_default())
        })
    }

    /// Run one prepared command. Any non-zero exit, timeout or cancellation
    /// becomes a typed error; a run that did not succeed is never reported as Ok.
    fn execute(
        &self,
        handler: &HandlerSpec,
        spec: &CommandSpec,
        timeout: Duration,
        stdin: Option<&[u8]>,
    ) -> ArchiveResult<ProcessOutcome> {
        self.execute_with(
            handler,
            spec,
            timeout,
            RunOptions {
                stdin,
                control: self.control.as_deref(),
                ..RunOptions::default()
            },
        )
    }

    fn execute_with(
        &self,
        handler: &HandlerSpec,
        spec: &CommandSpec,
        timeout: Duration,
        options: RunOptions<'_>,
    ) -> ArchiveResult<ProcessOutcome> {
        let outcome = run(&spec.program, &spec.args, timeout, options)?;
        if outcome.status == Some(0) && !outcome.timed_out && !outcome.cancelled {
            Ok(outcome)
        } else {
            Err(ArchiveError::from_outcome(&handler.name, &outcome))
        }
    }

    pub fn list(&self, archive: &Path) -> ArchiveResult<ArchiveListing> {
        self.list_with_password(archive, None)
    }

    pub fn list_with_password(
        &self,
        archive: &Path,
        password: Option<&str>,
    ) -> ArchiveResult<ArchiveListing> {
        let format = format_of(archive)?;
        let handler = self.read_handler(format)?;
        let spec = build(handler, format, Op::List, archive, None, None, None)?;
        let stdin = password_input(handler, password)?;
        let outcome = self.execute(handler, &spec, LIST_TIMEOUT, stdin.as_deref())?;
        // Extraction checks every listed path, so half a listing must not pass for all of it.
        if outcome.stdout_truncated {
            return Err(ArchiveError::Unsupported(format!(
                "{} lists more entries than TimberStat can check",
                file_label(archive)
            )));
        }
        let parsed = parse_listing(handler.family, &outcome.stdout)?;
        Ok(listing(format, archive, parsed))
    }

    pub fn test(&self, archive: &Path) -> ArchiveResult<()> {
        self.test_with_password(archive, None)
    }

    pub fn test_with_password(&self, archive: &Path, password: Option<&str>) -> ArchiveResult<()> {
        let format = format_of(archive)?;
        let handler = self.read_handler(format)?;
        if handler.family == HandlerFamily::Tar {
            // tar has no test mode: extract into a scratch directory that is
            // deleted when `scratch` drops, even on failure.
            let scratch =
                tempfile::tempdir().map_err(|e| ArchiveError::io_error(std::env::temp_dir(), e))?;
            let spec = build(
                handler,
                format,
                Op::Extract,
                archive,
                Some(scratch.path()),
                None,
                None,
            )?;
            self.execute(handler, &spec, TEST_TIMEOUT, None)?;
            return Ok(());
        }
        let spec = build(handler, format, Op::Test, archive, None, None, None)?;
        let stdin = password_input(handler, password)?;
        self.execute(handler, &spec, TEST_TIMEOUT, stdin.as_deref())?;
        Ok(())
    }

    /// Extract everything into `dest_dir` (created when missing).
    pub fn extract(&self, archive: &Path, dest_dir: &Path) -> ArchiveResult<ArchiveListing> {
        self.extract_with(archive, dest_dir, &ExtractOptions::default())
    }

    /// Extract into the folder that holds the archive ("Extract here").
    pub fn extract_here(
        &self,
        archive: &Path,
        options: &ExtractOptions,
    ) -> ArchiveResult<ArchiveListing> {
        let dest = archive
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        self.extract_with(archive, dest, options)
    }

    /// Extract the selection (or everything) into `dest_dir`.
    ///
    /// Encrypted entries with no password return [`ArchiveError::PasswordRequired`]
    /// before any file is written. Single compressed files (gzip, xz, ...) are
    /// written to `dest_dir` under the archive name minus its compression suffix.
    pub fn extract_with(
        &self,
        archive: &Path,
        dest_dir: &Path,
        options: &ExtractOptions,
    ) -> ArchiveResult<ArchiveListing> {
        let format = format_of(archive)?;
        let handler = self.read_handler(format)?;
        let password = options.password.as_deref().filter(|p| !p.is_empty());
        let selection = options.selection.as_deref();
        std::fs::create_dir_all(dest_dir).map_err(|e| ArchiveError::io_error(dest_dir, e))?;

        if matches!(
            handler.family,
            HandlerFamily::Gzip | HandlerFamily::Bzip2 | HandlerFamily::Xz | HandlerFamily::Zstd
        ) {
            if selection.is_some() {
                return Err(ArchiveError::Unsupported(
                    "a single compressed file has no entries to select".into(),
                ));
            }
            let spec = build(handler, format, Op::Extract, archive, None, None, None)?;
            self.extract_stream(handler, &spec, archive, dest_dir, options.overwrite)?;
            return self.list(archive);
        }

        let listing = self.list_with_password(archive, password)?;
        if password.is_none() && listing.entries.iter().any(|entry| entry.encrypted) {
            return Err(ArchiveError::PasswordRequired(format!(
                "{} has encrypted entries",
                file_label(archive)
            )));
        }
        let plan = plan_extract(&listing, dest_dir, selection, options.overwrite)?;
        let selection = match &plan {
            ExtractPlan::Nothing => return Ok(listing),
            ExtractPlan::All => selection.map(<[String]>::to_vec),
            ExtractPlan::Only(entries) => Some(entries.clone()),
        };
        let mut spec = build(
            handler,
            format,
            Op::Extract,
            archive,
            Some(dest_dir),
            selection.as_deref(),
            None,
        )?;
        // unzip never overwrites with `-n`; the policy was checked above, so an
        // explicit Overwrite switches it to `-o`. 7-Zip (`-y`) and tar overwrite already.
        if handler.family == HandlerFamily::Unzip && options.overwrite == OverwritePolicy::Overwrite
        {
            for arg in &mut spec.args {
                if arg == "-n" {
                    *arg = "-o".to_owned();
                }
            }
        }
        let stdin = password_input(handler, password)?;
        self.execute(handler, &spec, WORK_TIMEOUT, stdin.as_deref())?;
        Ok(listing)
    }

    /// Decompresses a single-stream archive straight to disk, so its size does not matter. The
    /// data goes to a temporary file beside the target, which takes the target's name only once
    /// the handler has succeeded; a failed or stopped run leaves nothing behind.
    fn extract_stream(
        &self,
        handler: &HandlerSpec,
        spec: &CommandSpec,
        archive: &Path,
        dest_dir: &Path,
        policy: OverwritePolicy,
    ) -> ArchiveResult<()> {
        let target = dest_dir.join(stream_output_name(archive)?);
        if std::fs::symlink_metadata(&target).is_ok() {
            match policy {
                OverwritePolicy::Ask => return Err(ArchiveError::WouldOverwrite(vec![target])),
                OverwritePolicy::Skip => return Ok(()),
                OverwritePolicy::Overwrite => {}
            }
        }
        let mut builder = tempfile::Builder::new();
        builder.prefix(".timberstat-");
        // Temporary files are private by default; this one becomes an ordinary file.
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
        let part = builder
            .tempfile_in(dest_dir)
            .map_err(|e| ArchiveError::io_error(dest_dir, e))?;
        self.execute_with(
            handler,
            spec,
            WORK_TIMEOUT,
            RunOptions {
                control: self.control.as_deref(),
                stdout_file: Some(part.as_file()),
                ..RunOptions::default()
            },
        )?;
        let saved = if policy == OverwritePolicy::Overwrite {
            part.persist(&target)
        } else {
            part.persist_noclobber(&target)
        };
        match saved.map_err(|e| e.error) {
            Ok(_) => Ok(()),
            // The target appeared while the handler ran.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => match policy {
                OverwritePolicy::Skip => Ok(()),
                _ => Err(ArchiveError::WouldOverwrite(vec![target])),
            },
            Err(error) => Err(ArchiveError::io_error(&target, error)),
        }
    }

    /// Creates a new archive from `files`. Refuses when `archive` already
    /// exists: creating never rewrites or appends to a file that is there; use
    /// [`ArchiveManager::add`] to append.
    pub fn create(&self, archive: &Path, files: &[PathBuf]) -> ArchiveResult<()> {
        self.create_in(archive, files, None)
    }

    /// [`ArchiveManager::create`], storing each file under `base` by its path
    /// relative to `base` (so a tar does not record `Users/me/...`). Files
    /// outside `base` keep the path they were given.
    pub fn create_in(
        &self,
        archive: &Path,
        files: &[PathBuf],
        base: Option<&Path>,
    ) -> ArchiveResult<()> {
        if std::fs::symlink_metadata(archive).is_ok() {
            return Err(ArchiveError::ArchiveExists(archive.to_path_buf()));
        }
        self.write_files(Op::Create, archive, files, base)
    }

    /// Appends `files` to an existing archive.
    pub fn add(&self, archive: &Path, files: &[PathBuf]) -> ArchiveResult<()> {
        self.add_in(archive, files, None)
    }

    /// [`ArchiveManager::add`] with paths stored relative to `base`.
    pub fn add_in(
        &self,
        archive: &Path,
        files: &[PathBuf],
        base: Option<&Path>,
    ) -> ArchiveResult<()> {
        if !archive.is_file() {
            return Err(ArchiveError::Io {
                path: archive.to_path_buf(),
                detail: "the archive to add to does not exist".into(),
            });
        }
        self.write_files(Op::Add, archive, files, base)
    }

    fn write_files(
        &self,
        op: Op,
        archive: &Path,
        files: &[PathBuf],
        base: Option<&Path>,
    ) -> ArchiveResult<()> {
        if files.is_empty() {
            return Err(ArchiveError::Unsupported("no files to add".into()));
        }
        let format = format_of(archive)?;
        let handler = self.create_handler(format)?;
        // The handler runs inside `base`, so the archive path must not depend on the cwd.
        let archive =
            std::path::absolute(archive).map_err(|e| ArchiveError::io_error(archive, e))?;
        let files: Vec<PathBuf> = match base {
            Some(base) => files
                .iter()
                .map(|file| match file.strip_prefix(base) {
                    Ok(relative) if !relative.as_os_str().is_empty() => relative.to_path_buf(),
                    _ => file.clone(),
                })
                .collect(),
            None => files.to_vec(),
        };
        let spec = build(handler, format, op, &archive, None, None, Some(&files))?;
        let options = RunOptions {
            cwd: base,
            control: self.control.as_deref().filter(|_| op == Op::Create),
            ..RunOptions::default()
        };
        self.execute_with(handler, &spec, WORK_TIMEOUT, options)?;
        Ok(())
    }
}

/// What an extraction will actually run, after the safety and overwrite checks.
#[derive(Debug, PartialEq, Eq)]
enum ExtractPlan {
    /// Run with the caller's selection (or everything).
    All,
    /// Run with exactly these entries.
    Only(Vec<String>),
    /// Every target exists and the policy is Skip: run nothing.
    Nothing,
}

/// Refuses entries that would land outside `dest` (absolute paths, drive
/// prefixes, `..`) and links that lead there, then applies the overwrite policy to the files that exist.
fn plan_extract(
    listing: &ArchiveListing,
    dest: &Path,
    selection: Option<&[String]>,
    policy: OverwritePolicy,
) -> ArchiveResult<ExtractPlan> {
    let chosen = |path: &str| match selection {
        None => true,
        Some(selection) => selection.iter().any(|picked| {
            let picked = picked.trim_end_matches('/');
            path == picked
                || path
                    .strip_prefix(picked)
                    .is_some_and(|rest| rest.starts_with('/'))
        }),
    };
    let entries: Vec<&ParsedEntry> = listing
        .entries
        .iter()
        .filter(|entry| chosen(&entry.path.replace('\\', "/")))
        .collect();
    check_links(&entries)?;
    let mut files = Vec::new();
    let mut taken = Vec::new();
    for entry in entries {
        let path = entry.path.replace('\\', "/");
        // A file entry must name something below `dest`; `./` alone is only a folder.
        let target = safe_target(dest, &path)
            .filter(|target| entry.directory || target.as_path() != dest)
            .ok_or_else(|| {
                ArchiveError::UnsafeEntry(format!(
                    "{:?} would be written outside the destination",
                    entry.path
                ))
            })?;
        if entry.directory {
            continue;
        }
        if std::fs::symlink_metadata(&target).is_ok() {
            taken.push(target);
        } else {
            files.push(entry.path.clone());
        }
    }
    if taken.is_empty() {
        return Ok(ExtractPlan::All);
    }
    match policy {
        OverwritePolicy::Ask => Err(ArchiveError::WouldOverwrite(taken)),
        OverwritePolicy::Overwrite => Ok(ExtractPlan::All),
        OverwritePolicy::Skip if files.is_empty() => Ok(ExtractPlan::Nothing),
        OverwritePolicy::Skip => Ok(ExtractPlan::Only(files)),
    }
}

/// `dest` joined with an archive member path, or `None` when the member is
/// absolute or climbs out with `..`. `./` alone is `dest` itself.
fn safe_target(dest: &Path, member: &str) -> Option<PathBuf> {
    use std::path::Component;
    let mut out = dest.to_path_buf();
    for component in Path::new(member).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn format_of(archive: &Path) -> ArchiveResult<ArchiveFormat> {
    ArchiveFormat::from_path(archive)
        .ok_or_else(|| ArchiveError::UnknownFormat(archive.to_path_buf()))
}

fn file_label(archive: &Path) -> String {
    archive
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| archive.display().to_string())
}

/// Name of the decompressed file for a single-stream archive: `notes.txt.gz`
/// becomes `notes.txt`.
fn stream_output_name(archive: &Path) -> ArchiveResult<String> {
    archive
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| ArchiveError::UnknownFormat(archive.to_path_buf()))
}

/// Password bytes for a handler's stdin. Only 7-Zip can take one; asking any
/// other handler for a password is an explicit error, not a silent ignore.
fn password_input(handler: &HandlerSpec, password: Option<&str>) -> ArchiveResult<Option<Vec<u8>>> {
    let Some(password) = password.filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if handler.family != HandlerFamily::SevenZip {
        return Err(ArchiveError::Unsupported(format!(
            "{} cannot open password-protected archives; only 7-Zip can",
            handler.name
        )));
    }
    if password.contains(['\0', '\n', '\r']) {
        return Err(ArchiveError::Unsupported(
            "a password cannot contain line breaks".into(),
        ));
    }
    let mut bytes = password.as_bytes().to_vec();
    bytes.push(b'\n');
    Ok(Some(bytes))
}

/// Pick the parser by the handler that produced the output, not the format:
/// 7-Zip prints `-slt` blocks for every format it reads.
fn parse_listing(family: HandlerFamily, stdout: &str) -> ArchiveResult<ParsedListing> {
    match family {
        HandlerFamily::SevenZip => Ok(parse_7z(stdout)),
        HandlerFamily::Tar => Ok(parse_tar_verbose(stdout)),
        HandlerFamily::Unzip => Ok(parse_unzip(stdout)),
        HandlerFamily::Xz => Ok(parse_xz_robot(stdout)),
        HandlerFamily::Gzip | HandlerFamily::Zstd => Ok(parse_stream_listing(stdout)),
        other => Err(ArchiveError::Unsupported(format!(
            "{} listing is not supported",
            other.label()
        ))),
    }
}

/// Build the public listing. Without a handler-reported compressed total, the
/// archive file's own size is the compressed size.
fn listing(format: ArchiveFormat, archive: &Path, parsed: ParsedListing) -> ArchiveListing {
    let on_disk = std::fs::metadata(archive).ok().map(|meta| meta.len());
    ArchiveListing {
        format,
        path: archive.to_path_buf(),
        entries: parsed.entries,
        total_original: parsed.total_original,
        total_compressed: parsed.total_compressed.or(on_disk),
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    fn entry(path: &str, directory: bool) -> ParsedEntry {
        ParsedEntry {
            path: path.into(),
            size: Some(1),
            packed: Some(1),
            directory,
            encrypted: false,
            link: None,
        }
    }

    fn listing(entries: Vec<ParsedEntry>) -> ArchiveListing {
        ArchiveListing {
            format: ArchiveFormat::Zip,
            path: PathBuf::from("a.zip"),
            entries,
            total_original: None,
            total_compressed: None,
        }
    }

    #[test]
    fn entries_that_escape_the_destination_are_refused() {
        let dest = tempfile::tempdir().unwrap();
        for bad in ["../evil.txt", "a/../../evil.txt", "/etc/passwd"] {
            let result = plan_extract(
                &listing(vec![entry(bad, false)]),
                dest.path(),
                None,
                OverwritePolicy::Overwrite,
            );
            assert!(matches!(result, Err(ArchiveError::UnsafeEntry(_))), "{bad}");
        }
    }

    #[test]
    fn existing_files_follow_the_policy() {
        let dest = tempfile::tempdir().unwrap();
        std::fs::create_dir(dest.path().join("d")).unwrap();
        std::fs::write(dest.path().join("d/old.txt"), b"x").unwrap();
        let archive = listing(vec![
            entry("d", true),
            entry("d/old.txt", false),
            entry("d/new.txt", false),
        ]);
        match plan_extract(&archive, dest.path(), None, OverwritePolicy::Ask) {
            Err(ArchiveError::WouldOverwrite(paths)) => {
                assert_eq!(paths, vec![dest.path().join("d").join("old.txt")])
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            plan_extract(&archive, dest.path(), None, OverwritePolicy::Overwrite).unwrap(),
            ExtractPlan::All
        );
        assert_eq!(
            plan_extract(&archive, dest.path(), None, OverwritePolicy::Skip).unwrap(),
            ExtractPlan::Only(vec!["d/new.txt".into()])
        );
        let only_old = vec!["d/old.txt".to_owned()];
        assert_eq!(
            plan_extract(
                &archive,
                dest.path(),
                Some(&only_old),
                OverwritePolicy::Skip
            )
            .unwrap(),
            ExtractPlan::Nothing
        );
    }

    #[test]
    fn a_folder_selection_covers_its_members() {
        let dest = tempfile::tempdir().unwrap();
        std::fs::create_dir(dest.path().join("d")).unwrap();
        std::fs::write(dest.path().join("d/x"), b"x").unwrap();
        let archive = listing(vec![entry("d/x", false), entry("dx", false)]);
        let pick = vec!["d/".to_owned()];
        assert!(matches!(
            plan_extract(&archive, dest.path(), Some(&pick), OverwritePolicy::Ask),
            Err(ArchiveError::WouldOverwrite(_))
        ));
        let pick = vec!["dx".to_owned()];
        assert_eq!(
            plan_extract(&archive, dest.path(), Some(&pick), OverwritePolicy::Ask).unwrap(),
            ExtractPlan::All
        );
    }

    #[test]
    fn create_refuses_an_existing_archive() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("out.zip");
        std::fs::write(&archive, b"PK").unwrap();
        let result = ArchiveManager::new().create(&archive, &[dir.path().join("x")]);
        assert!(
            matches!(result, Err(ArchiveError::ArchiveExists(_))),
            "{result:?}"
        );
    }
}
