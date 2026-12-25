//! argv builders for each handler family and operation.
//!
//! Nothing here runs a process: the engine calls [`crate::runner::run`] with
//! the argv these functions return. A format the family cannot serve yields
//! [`OpError::Unsupported`], which the engine reports instead of faking success.

use std::path::{Path, PathBuf};

use crate::error::{ArchiveError, ArchiveResult};
use crate::format::ArchiveFormat;
use crate::handler::{HandlerFamily, HandlerSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    List,
    Test,
    Extract,
    Create,
    Add,
}

/// A ready-to-run handler invocation.
#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Why an operation cannot be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpError {
    pub reason: String,
}

impl OpError {
    fn unsupported(format: ArchiveFormat, handler: &HandlerSpec, what: &str) -> Self {
        Self {
            reason: format!(
                "{} cannot {} a {} archive",
                handler.name,
                what,
                format.label()
            ),
        }
    }

    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

fn sevenzip_type(format: ArchiveFormat) -> Option<&'static str> {
    match format {
        ArchiveFormat::Zip => Some("zip"),
        ArchiveFormat::SevenZip => Some("7z"),
        ArchiveFormat::Tar => Some("tar"),
        ArchiveFormat::Gzip => Some("gzip"),
        ArchiveFormat::Bzip2 => Some("bzip2"),
        ArchiveFormat::Xz => Some("xz"),
        ArchiveFormat::Zstandard => Some("zstd"),
        _ => None,
    }
}

fn single_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A path as a handler argument. A relative name that starts with `-` or `@` would be read as a
/// switch or a list file, so it is written as `./-name`, which means the same file.
fn path_arg(path: &Path) -> String {
    let text = single_string(path);
    if text.starts_with(['-', '@']) {
        format!("./{text}")
    } else {
        text
    }
}

impl From<OpError> for ArchiveError {
    fn from(error: OpError) -> Self {
        ArchiveError::Unsupported(error.reason)
    }
}

/// Reject selection values a handler would read as switches (`-rf`), or that
/// are empty or contain control characters. Names are otherwise passed as-is.
pub fn validate_selection(selection: &[String]) -> ArchiveResult<()> {
    for entry in selection {
        if entry.is_empty() || entry.starts_with('-') || entry.contains(['\0', '\n', '\r']) {
            return Err(ArchiveError::UnsafeEntry(format!(
                "{entry:?} cannot be used as a selection"
            )));
        }
    }
    Ok(())
}

/// Build the argv for `op` on `archive`.
pub fn build(
    handler: &HandlerSpec,
    format: ArchiveFormat,
    op: Op,
    archive: &Path,
    dest_dir: Option<&Path>,
    selection: Option<&[String]>,
    files: Option<&[PathBuf]>,
) -> ArchiveResult<CommandSpec> {
    if let (Op::Extract, Some(selection)) = (op, selection) {
        validate_selection(selection)?;
    }
    let program = handler.program.clone();
    let archive_arg = path_arg(archive);

    let args = match (handler.family, op) {
        // ------------------------------------------------------------------
        // 7-Zip family (7z, NanaZip console)
        // ------------------------------------------------------------------
        (HandlerFamily::SevenZip, Op::List) => vec!["l".into(), "-slt".into(), archive_arg],
        (HandlerFamily::SevenZip, Op::Test) => vec!["t".into(), archive_arg],
        (HandlerFamily::SevenZip, Op::Extract) => {
            let dest = dest_dir.ok_or(OpError::new(
                "7-Zip extraction needs a destination directory",
            ))?;
            let mut argv = vec![
                "x".to_owned(),
                "-y".to_owned(),
                format!("-o{}", single_string(dest)),
                archive_arg,
            ];
            if let Some(selection) = selection {
                // A bare `@name` is a list file to 7-Zip; `-i!` takes the name itself.
                argv.extend(selection.iter().map(|entry| {
                    if entry.starts_with('@') {
                        format!("-i!{entry}")
                    } else {
                        entry.clone()
                    }
                }));
            }
            argv
        }
        (HandlerFamily::SevenZip, Op::Create) => {
            let kind = sevenzip_type(format)
                .ok_or_else(|| OpError::unsupported(format, handler, "create"))?;
            let mut argv = vec![
                "a".to_owned(),
                "-y".to_owned(),
                format!("-t{kind}"),
                archive_arg,
            ];
            if let Some(files) = files {
                argv.extend(files.iter().map(|p| path_arg(p)));
            }
            argv
        }
        (HandlerFamily::SevenZip, Op::Add) => {
            let mut argv = vec!["a".to_owned(), "-y".to_owned(), archive_arg];
            if let Some(files) = files {
                argv.extend(files.iter().map(|p| path_arg(p)));
            }
            argv
        }

        // ------------------------------------------------------------------
        // tar / bsdtar family
        // ------------------------------------------------------------------
        (HandlerFamily::Tar, Op::List) => vec!["-tvf".into(), archive_arg],
        (HandlerFamily::Tar, Op::Extract) => {
            let dest =
                dest_dir.ok_or(OpError::new("tar extraction needs a destination directory"))?;
            let mut argv = vec![
                "-xf".to_owned(),
                archive_arg,
                "-C".to_owned(),
                single_string(dest),
            ];
            if let Some(selection) = selection {
                argv.extend(selection.iter().cloned());
            }
            argv
        }
        (HandlerFamily::Tar, Op::Create) => {
            let compress = match format {
                ArchiveFormat::Tar => "",
                ArchiveFormat::TarGz | ArchiveFormat::TarXz | ArchiveFormat::TarZst => "-a",
                _ => {
                    return Err(OpError::unsupported(format, handler, "create").into());
                }
            };
            let mut argv: Vec<String> = Vec::new();
            if !compress.is_empty() {
                argv.push(compress.to_owned());
            }
            argv.push("-cf".to_owned());
            argv.push(archive_arg);
            if let Some(files) = files {
                argv.extend(files.iter().map(|p| path_arg(p)));
            }
            argv
        }
        (HandlerFamily::Tar, Op::Add) => {
            if format != ArchiveFormat::Tar {
                return Err(OpError::new(format!(
                    "tar cannot add to a compressed {} archive; create a new archive instead",
                    format.label()
                ))
                .into());
            }
            let mut argv = vec!["-rf".to_owned(), archive_arg];
            if let Some(files) = files {
                argv.extend(files.iter().map(|p| path_arg(p)));
            }
            argv
        }
        (HandlerFamily::Tar, Op::Test) => {
            return Err(OpError::new(
                "tar has no test mode; the engine tests by extracting to a temporary directory",
            )
            .into());
        }

        // ------------------------------------------------------------------
        // unzip
        // ------------------------------------------------------------------
        (HandlerFamily::Unzip, Op::List) => vec!["-l".into(), archive_arg],
        (HandlerFamily::Unzip, Op::Test) => vec!["-t".into(), archive_arg],
        (HandlerFamily::Unzip, Op::Extract) => {
            let dest = dest_dir.ok_or(OpError::new("unzip needs a destination directory"))?;
            let mut argv = vec![
                "-n".to_owned(),
                "-d".to_owned(),
                single_string(dest),
                archive_arg,
            ];
            if let Some(selection) = selection {
                argv.extend(selection.iter().cloned());
            }
            argv
        }
        (HandlerFamily::Unzip, Op::Create) | (HandlerFamily::Unzip, Op::Add) => {
            return Err(OpError::unsupported(format, handler, "create").into());
        }

        // ------------------------------------------------------------------
        // zip CLI
        // ------------------------------------------------------------------
        (HandlerFamily::Zip, Op::Create) => {
            let mut argv = vec!["-r".to_owned(), archive_arg];
            if let Some(files) = files {
                argv.extend(files.iter().map(|p| path_arg(p)));
            }
            argv
        }
        (HandlerFamily::Zip, Op::Add) => {
            let mut argv = vec![archive_arg];
            if let Some(files) = files {
                argv.extend(files.iter().map(|p| path_arg(p)));
            }
            argv
        }
        (HandlerFamily::Zip, Op::List)
        | (HandlerFamily::Zip, Op::Test)
        | (HandlerFamily::Zip, Op::Extract) => {
            return Err(OpError::unsupported(format, handler, "read").into());
        }

        // ------------------------------------------------------------------
        // Single-stream compressors (gzip, bzip2, xz, zstd).
        // Extraction streams the decompressed bytes to stdout; the engine
        // writes them to the destination. Creation would also need stdout
        // redirection, so it is refused here rather than silently doing nothing.
        // ------------------------------------------------------------------
        (HandlerFamily::Xz, Op::List) => vec!["--robot".into(), "-l".into(), archive_arg],
        (HandlerFamily::Gzip, Op::List) | (HandlerFamily::Zstd, Op::List) => {
            vec!["-l".into(), archive_arg]
        }
        (HandlerFamily::Bzip2, Op::List) => {
            return Err(OpError::new(
                "bzip2 has no listing mode; only the compressed size is known",
            )
            .into());
        }
        (
            HandlerFamily::Gzip | HandlerFamily::Bzip2 | HandlerFamily::Xz | HandlerFamily::Zstd,
            Op::Test,
        ) => vec!["-t".into(), archive_arg],
        (
            HandlerFamily::Gzip | HandlerFamily::Bzip2 | HandlerFamily::Xz | HandlerFamily::Zstd,
            Op::Extract,
        ) => vec!["-d".into(), "-c".into(), archive_arg],
        (
            HandlerFamily::Gzip | HandlerFamily::Bzip2 | HandlerFamily::Xz | HandlerFamily::Zstd,
            Op::Create,
        ) => {
            return Err(OpError::new(format!(
                "{} writes a single stream to stdout; create the archive with 7-Zip instead",
                handler.name
            ))
            .into());
        }
        (
            HandlerFamily::Gzip | HandlerFamily::Bzip2 | HandlerFamily::Xz | HandlerFamily::Zstd,
            Op::Add,
        ) => {
            return Err(OpError::new("single-stream compressors cannot add files").into());
        }

        // Everything else (UnRar, unsupported pairs) has no argv yet.
        _ => {
            return Err(OpError::unsupported(format, handler, "run this operation on").into());
        }
    };

    Ok(CommandSpec { program, args })
}
