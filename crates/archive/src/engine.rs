//! Public manager: detection + execution + parsing wired together.
//!
//! Nothing here uses shell strings: [`crate::runner::run`] receives the argv
//! produced by [`crate::ops::build`], every time.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{ArchiveError, ArchiveResult};
use crate::format::ArchiveFormat;
use crate::handler::{HandlerCatalog, HandlerFamily, HandlerSpec};
use crate::ops::{CommandSpec, Op, build};
use crate::parse::{
    ParsedListing, parse_7z, parse_stream_listing, parse_tar_verbose, parse_unzip, parse_xz_robot,
};
use crate::runner::{ProcessOutcome, RunOptions, run};

const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const TEST_TIMEOUT: Duration = Duration::from_secs(120);
const WORK_TIMEOUT: Duration = Duration::from_secs(300);

/// A parsed archive listing produced by a handler.
#[derive(Debug, Clone)]
pub struct ArchiveListing {
    pub format: ArchiveFormat,
    pub path: PathBuf,
    pub entries: Vec<crate::parse::ParsedEntry>,
    pub total_original: Option<u64>,
    pub total_compressed: Option<u64>,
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
}

pub struct ArchiveManager {
    catalog: HandlerCatalog,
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
        Self { catalog }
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
        })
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
        let options = RunOptions {
            stdin,
            ..RunOptions::default()
        };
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
            let outcome = self.execute(handler, &spec, WORK_TIMEOUT, None)?;
            let name = stream_output_name(archive)?;
            let target = dest_dir.join(&name);
            std::fs::write(&target, &outcome.stdout_bytes)
                .map_err(|e| ArchiveError::io_error(&target, e))?;
            return self.list(archive);
        }

        let listing = self.list_with_password(archive, password)?;
        if password.is_none() && listing.entries.iter().any(|entry| entry.encrypted) {
            return Err(ArchiveError::PasswordRequired(format!(
                "{} has encrypted entries",
                file_label(archive)
            )));
        }
        let spec = build(
            handler,
            format,
            Op::Extract,
            archive,
            Some(dest_dir),
            selection,
            None,
        )?;
        let stdin = password_input(handler, password)?;
        self.execute(handler, &spec, WORK_TIMEOUT, stdin.as_deref())?;
        Ok(listing)
    }

    pub fn create(&self, archive: &Path, files: &[PathBuf]) -> ArchiveResult<()> {
        let format = format_of(archive)?;
        let handler = self.create_handler(format)?;
        let spec = build(
            handler,
            format,
            Op::Create,
            archive,
            None,
            None,
            Some(files),
        )?;
        self.execute(handler, &spec, WORK_TIMEOUT, None)?;
        Ok(())
    }

    pub fn add(&self, archive: &Path, files: &[PathBuf]) -> ArchiveResult<()> {
        let format = format_of(archive)?;
        let handler = self.create_handler(format)?;
        let spec = build(handler, format, Op::Add, archive, None, None, Some(files))?;
        self.execute(handler, &spec, WORK_TIMEOUT, None)?;
        Ok(())
    }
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
