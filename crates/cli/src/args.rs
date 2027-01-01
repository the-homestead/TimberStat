use std::{ffi::OsString, path::PathBuf};

use timberstat_hashing::Algorithm;

use crate::{
    archive_args::ArchiveCommand,
    error::{CliError, CliResult},
    manifest_command::ManifestCommand,
};

pub const HELP: &str = "TimberStat headless CLI\n\n\
Usage:\n\
  timberstat-cli scan <path> [<path>...] [--format json|csv] [--out <file>] [--overwrite]\n\
  timberstat-cli large <path> --top <N>\n\
  timberstat-cli hash <file|folder> [--algorithm a[,b...]]\n\
  timberstat-cli dupes <path> [--format json|csv] [--out <file>] [--overwrite]\n\
  timberstat-cli compare <scanA.json|scanA.tscan> <scanB.json|scanB.tscan>\n\
  timberstat-cli profile run <inventory|large-files|duplicates> <path>\n\
  timberstat-cli manifest create|verify ... (run 'manifest --help')\n\
  timberstat-cli archive handlers|list|test|extract|create|add ... (run 'archive --help')\n\
  timberstat-cli explorer-menu add|remove   (Windows)\n\n\
scan, large and dupes also take --exclude-ext <ext,ext> and --exclude <folder> (repeatable).\n\
They add to the exclusions saved in Settings. Several scan paths are walked as one tree.\n\
hash algorithms: crc32, xxh3, md5, sha1, sha256, sha512, blake3 (default). Give several, comma\n\
separated, to read the input once for all of them. A folder hashes every regular file under it.\n\
Progress and diagnostics go to stderr; data goes to stdout or --out.\n\
Exit codes: 0 success, 1 failure, 2 usage, 3 partial result, 130 cancelled.\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Csv,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    pub format: Format,
    pub out: Option<PathBuf>,
    pub overwrite: bool,
}

impl ExportOptions {
    pub fn json_stdout() -> Self {
        Self {
            format: Format::Json,
            out: None,
            overwrite: false,
        }
    }
}

/// Exclusions given on the command line. They add to the ones saved in Settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    /// File types to leave out, as written (`iso`, `.tmp`, `log,bak`).
    pub exclude_extensions: Vec<String>,
    /// Folders to leave out, with everything beneath them.
    pub exclude: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Scan {
        roots: Vec<PathBuf>,
        filters: Filters,
        export: ExportOptions,
    },
    Large {
        root: PathBuf,
        filters: Filters,
        top: usize,
    },
    Hash {
        file: PathBuf,
        algorithms: Vec<Algorithm>,
    },
    Dupes {
        root: PathBuf,
        filters: Filters,
        export: ExportOptions,
    },
    Compare {
        before: PathBuf,
        after: PathBuf,
    },
    Profile {
        name: String,
        root: PathBuf,
    },
    Archive(ArchiveCommand),
    Manifest(ManifestCommand),
    /// Run by the Windows installer, so it is not in the help.
    #[cfg(windows)]
    UserPath(crate::user_path::PathEdit),
    #[cfg(windows)]
    ExplorerMenu(crate::explorer_menu::MenuEdit),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> CliResult<Command> {
    let args: Vec<OsString> = args.into_iter().collect();
    let Some(command) = args.first() else {
        return Err(CliError::usage("missing command"));
    };
    let rest = &args[1..];
    match command.to_str() {
        Some("--help" | "-h" | "help") if rest.is_empty() => Ok(Command::Help),
        Some("--version" | "-V") if rest.is_empty() => Ok(Command::Version),
        Some("scan") => parse_export_command(rest, true),
        Some("large") => parse_large(rest),
        Some("hash") => parse_hash(rest),
        Some("dupes") => parse_export_command(rest, false),
        Some("compare") => parse_compare(rest),
        Some("profile") => parse_profile(rest),
        Some("archive") => crate::archive_args::parse(rest).map(Command::Archive),
        Some("manifest") => crate::manifest_command::parse(rest).map(Command::Manifest),
        #[cfg(windows)]
        Some("path") => crate::user_path::parse(rest).map(Command::UserPath),
        #[cfg(windows)]
        Some("explorer-menu") => crate::explorer_menu::parse(rest).map(Command::ExplorerMenu),
        Some(other) => Err(CliError::usage(format!("unknown command '{other}'"))),
        None => Err(CliError::usage("command must be valid Unicode")),
    }
}

fn parse_export_command(args: &[OsString], scan: bool) -> CliResult<Command> {
    if help_only(args) {
        return Ok(Command::Help);
    }
    let (mut roots, filters, export) = parse_path_and_export(args, scan)?;
    if scan {
        Ok(Command::Scan {
            roots,
            filters,
            export,
        })
    } else {
        Ok(Command::Dupes {
            root: roots.remove(0),
            filters,
            export,
        })
    }
}

/// Reads `--exclude-ext` or `--exclude` at `index` into `filters`. Returns false for any other
/// argument.
fn take_filter(args: &[OsString], index: &mut usize, filters: &mut Filters) -> CliResult<bool> {
    let arg = &args[*index];
    if arg == "--exclude-ext" {
        let value = unicode(take_value(args, index, "--exclude-ext")?, "--exclude-ext")?;
        filters.exclude_extensions.push(value);
        Ok(true)
    } else if arg == "--exclude" {
        filters
            .exclude
            .push(PathBuf::from(take_value(args, index, "--exclude")?));
        Ok(true)
    } else {
        Ok(false)
    }
}

fn parse_path_and_export(
    args: &[OsString],
    many: bool,
) -> CliResult<(Vec<PathBuf>, Filters, ExportOptions)> {
    let mut roots = Vec::new();
    let mut filters = Filters::default();
    let mut format = Format::Json;
    let mut out = None;
    let mut overwrite = false;
    let mut index = 0;
    let mut options = true;
    while index < args.len() {
        let arg = &args[index];
        if options && arg == "--" {
            options = false;
        } else if options && arg == "--format" {
            let value = take_value(args, &mut index, "--format")?;
            format = match value.to_str() {
                Some("json") => Format::Json,
                Some("csv") => Format::Csv,
                _ => return Err(CliError::usage("--format must be json or csv")),
            };
        } else if options && arg == "--out" {
            out = Some(PathBuf::from(take_value(args, &mut index, "--out")?));
        } else if options && arg == "--overwrite" {
            overwrite = true;
        } else if options && take_filter(args, &mut index, &mut filters)? {
        } else if options && arg.to_string_lossy().starts_with('-') {
            return Err(CliError::usage(format!(
                "unknown option '{}'",
                arg.to_string_lossy()
            )));
        } else {
            if !many && !roots.is_empty() {
                return Err(CliError::usage("only one input path is accepted"));
            }
            roots.push(PathBuf::from(arg));
        }
        index += 1;
    }
    if roots.is_empty() {
        return Err(CliError::usage("missing input path"));
    }
    if overwrite && out.is_none() {
        return Err(CliError::usage("--overwrite requires --out"));
    }
    Ok((
        roots,
        filters,
        ExportOptions {
            format,
            out,
            overwrite,
        },
    ))
}

fn parse_large(args: &[OsString]) -> CliResult<Command> {
    if help_only(args) {
        return Ok(Command::Help);
    }
    let mut root = None;
    let mut top = None;
    let mut filters = Filters::default();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if take_filter(args, &mut index, &mut filters)? {
        } else if arg == "--top" {
            let value = take_value(args, &mut index, "--top")?;
            let value = unicode(value, "--top")?;
            top = Some(
                value
                    .parse::<usize>()
                    .map_err(|_| CliError::usage("--top must be a positive integer"))?,
            );
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(CliError::usage(format!(
                "unknown option '{}'",
                arg.to_string_lossy()
            )));
        } else if root.replace(PathBuf::from(arg)).is_some() {
            return Err(CliError::usage("large accepts exactly one path"));
        }
        index += 1;
    }
    let root = root.ok_or_else(|| CliError::usage("large requires a path"))?;
    let top = top.ok_or_else(|| CliError::usage("large requires --top N"))?;
    if top == 0 {
        return Err(CliError::usage("--top must be greater than zero"));
    }
    Ok(Command::Large { root, filters, top })
}

fn parse_hash(args: &[OsString]) -> CliResult<Command> {
    if help_only(args) {
        return Ok(Command::Help);
    }
    let mut file = None;
    let mut algorithms: Vec<Algorithm> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--algorithm" || arg == "--algo" {
            let value = unicode(take_value(args, &mut index, "--algorithm")?, "--algorithm")?;
            for name in value.split(',').filter(|name| !name.trim().is_empty()) {
                let algorithm = name
                    .parse::<Algorithm>()
                    .map_err(|error| CliError::usage(error.to_string()))?;
                if !algorithms.contains(&algorithm) {
                    algorithms.push(algorithm);
                }
            }
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(CliError::usage(format!(
                "unknown option '{}'",
                arg.to_string_lossy()
            )));
        } else if file.replace(PathBuf::from(arg)).is_some() {
            return Err(CliError::usage("hash accepts exactly one file"));
        }
        index += 1;
    }
    if algorithms.is_empty() {
        algorithms.push(Algorithm::Blake3);
    }
    Ok(Command::Hash {
        file: file.ok_or_else(|| CliError::usage("hash requires a file or folder"))?,
        algorithms,
    })
}

fn parse_compare(args: &[OsString]) -> CliResult<Command> {
    if help_only(args) {
        return Ok(Command::Help);
    }
    if args.len() != 2 {
        return Err(CliError::usage(
            "compare requires exactly two .json or .tscan files",
        ));
    }
    Ok(Command::Compare {
        before: PathBuf::from(&args[0]),
        after: PathBuf::from(&args[1]),
    })
}

fn parse_profile(args: &[OsString]) -> CliResult<Command> {
    if help_only(args) {
        return Ok(Command::Help);
    }
    if args.len() != 3 || args[0] != "run" {
        return Err(CliError::usage(
            "usage: profile run <inventory|large-files|duplicates> <path>",
        ));
    }
    Ok(Command::Profile {
        name: unicode(args[1].clone(), "profile name")?,
        root: PathBuf::from(&args[2]),
    })
}

pub(crate) fn take_value(args: &[OsString], index: &mut usize, flag: &str) -> CliResult<OsString> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| CliError::usage(format!("{flag} requires a value")))
}

pub(crate) fn unicode(value: OsString, name: &str) -> CliResult<String> {
    value
        .into_string()
        .map_err(|_| CliError::usage(format!("{name} must be valid Unicode")))
}

pub(crate) fn help_only(args: &[OsString]) -> bool {
    args.len() == 1 && (args[0] == "--help" || args[0] == "-h")
}
