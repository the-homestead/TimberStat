//! Argument parsing for `timberstat-cli archive ...`. Kept apart from `args.rs` to stay small.

use std::{ffi::OsString, path::PathBuf};

use timberstat_archive::OverwritePolicy;

use crate::error::{CliError, CliResult};

pub const HELP: &str = "Archive commands (ZIP, 7z, RAR, TAR and compressed TAR, GZIP, BZIP2, XZ, Zstandard)\n\n\
Usage:\n\
  timberstat-cli archive handlers\n\
  timberstat-cli archive list <archive> [--format text|json]\n\
  timberstat-cli archive test <archive>\n\
  timberstat-cli archive extract <archive> --to <dir> [--overwrite | --skip-existing] [--only <entry>]...\n\
  timberstat-cli archive create <archive> <file>... [--base <dir>]\n\
  timberstat-cli archive add <archive> <file>... [--base <dir>]\n\n\
Handlers are installed programs (7-Zip, NanaZip, WinRAR, tar, unzip, ...) found on this host.\n\
Nothing is assumed installed: a format without a handler reports which one is missing.\n\
extract writes only inside --to, and only when you run it. Entries that would land outside --to\n\
are refused. Files already in --to are never replaced unless you pass --overwrite; --skip-existing\n\
extracts only the entries whose target is free.\n\
create refuses an archive that already exists; add appends to one. --base stores each file by its\n\
path relative to that folder.\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveCommand {
    Help,
    Handlers,
    List {
        file: PathBuf,
        format: ListFormat,
    },
    Test {
        file: PathBuf,
    },
    Extract {
        file: PathBuf,
        to: PathBuf,
        overwrite: OverwritePolicy,
        only: Vec<String>,
    },
    Create {
        archive: PathBuf,
        files: Vec<PathBuf>,
        base: Option<PathBuf>,
    },
    Add {
        archive: PathBuf,
        files: Vec<PathBuf>,
        base: Option<PathBuf>,
    },
}

/// Parses the words after `archive`.
pub fn parse(args: &[OsString]) -> CliResult<ArchiveCommand> {
    let Some(sub) = args.first() else {
        return Err(CliError::usage(
            "archive requires a subcommand: handlers, list, test or extract",
        ));
    };
    let rest = &args[1..];
    if matches!(sub.to_str(), Some("--help" | "-h" | "help")) {
        return Ok(ArchiveCommand::Help);
    }
    if rest.len() == 1 && matches!(rest[0].to_str(), Some("--help" | "-h")) {
        return Ok(ArchiveCommand::Help);
    }
    match sub.to_str() {
        Some("handlers") => no_positionals(rest, "handlers").map(|()| ArchiveCommand::Handlers),
        Some("list") => parse_list(rest),
        Some("test") => Ok(ArchiveCommand::Test {
            file: single_file(rest, "test")?,
        }),
        Some("extract") => parse_extract(rest),
        Some("create") => parse_write(rest, true),
        Some("add") => parse_write(rest, false),
        Some(other) => Err(CliError::usage(format!(
            "unknown archive subcommand '{other}'"
        ))),
        None => Err(CliError::usage("archive subcommand must be valid Unicode")),
    }
}

fn parse_list(args: &[OsString]) -> CliResult<ArchiveCommand> {
    let mut file = None;
    let mut format = ListFormat::Text;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--format" {
            let value = take_value(args, &mut index, "--format")?;
            format = match value.to_str() {
                Some("text") => ListFormat::Text,
                Some("json") => ListFormat::Json,
                _ => return Err(CliError::usage("--format must be text or json")),
            };
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(unknown_option(arg));
        } else if file.replace(PathBuf::from(arg)).is_some() {
            return Err(CliError::usage("archive list accepts exactly one archive"));
        }
        index += 1;
    }
    let file = file.ok_or_else(|| CliError::usage("archive list requires an archive"))?;
    Ok(ArchiveCommand::List { file, format })
}

fn parse_extract(args: &[OsString]) -> CliResult<ArchiveCommand> {
    let mut file = None;
    let mut to = None;
    let mut overwrite = OverwritePolicy::Ask;
    let mut only = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--to" {
            to = Some(PathBuf::from(take_value(args, &mut index, "--to")?));
        } else if arg == "--overwrite" || arg == "--skip-existing" {
            if overwrite != OverwritePolicy::Ask {
                return Err(CliError::usage(
                    "--overwrite and --skip-existing are exclusive",
                ));
            }
            overwrite = if arg == "--overwrite" {
                OverwritePolicy::Overwrite
            } else {
                OverwritePolicy::Skip
            };
        } else if arg == "--only" {
            let value = take_value(args, &mut index, "--only")?;
            only.push(
                value
                    .into_string()
                    .map_err(|_| CliError::usage("--only must be valid Unicode"))?,
            );
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(unknown_option(arg));
        } else if file.replace(PathBuf::from(arg)).is_some() {
            return Err(CliError::usage(
                "archive extract accepts exactly one archive",
            ));
        }
        index += 1;
    }
    let file = file.ok_or_else(|| CliError::usage("archive extract requires an archive"))?;
    let to = to.ok_or_else(|| CliError::usage("archive extract requires --to <dir>"))?;
    Ok(ArchiveCommand::Extract {
        file,
        to,
        overwrite,
        only,
    })
}

fn parse_write(args: &[OsString], create: bool) -> CliResult<ArchiveCommand> {
    let name = if create { "create" } else { "add" };
    let mut archive = None;
    let mut files = Vec::new();
    let mut base = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--base" {
            base = Some(PathBuf::from(take_value(args, &mut index, "--base")?));
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(unknown_option(arg));
        } else if archive.is_none() {
            archive = Some(PathBuf::from(arg));
        } else {
            files.push(PathBuf::from(arg));
        }
        index += 1;
    }
    let archive =
        archive.ok_or_else(|| CliError::usage(format!("archive {name} requires an archive")))?;
    if files.is_empty() {
        return Err(CliError::usage(format!(
            "archive {name} requires at least one file"
        )));
    }
    Ok(if create {
        ArchiveCommand::Create {
            archive,
            files,
            base,
        }
    } else {
        ArchiveCommand::Add {
            archive,
            files,
            base,
        }
    })
}

fn single_file(args: &[OsString], name: &str) -> CliResult<PathBuf> {
    let mut file = None;
    for arg in args {
        if arg.to_string_lossy().starts_with('-') {
            return Err(unknown_option(arg));
        }
        if file.replace(PathBuf::from(arg)).is_some() {
            return Err(CliError::usage(format!(
                "archive {name} accepts exactly one archive"
            )));
        }
    }
    file.ok_or_else(|| CliError::usage(format!("archive {name} requires an archive")))
}

fn no_positionals(args: &[OsString], name: &str) -> CliResult<()> {
    match args.first() {
        None => Ok(()),
        Some(arg) => Err(CliError::usage(format!(
            "archive {name} takes no arguments, got '{}'",
            arg.to_string_lossy()
        ))),
    }
}

fn take_value(args: &[OsString], index: &mut usize, flag: &str) -> CliResult<OsString> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| CliError::usage(format!("{flag} requires a value")))
}

fn unknown_option(arg: &OsString) -> CliError {
    CliError::usage(format!("unknown option '{}'", arg.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn list_defaults_to_text() {
        assert_eq!(
            parse(&os(&["list", "a.zip"])),
            Ok(ArchiveCommand::List {
                file: PathBuf::from("a.zip"),
                format: ListFormat::Text,
            })
        );
    }

    #[test]
    fn list_takes_json_and_rejects_other_formats() {
        assert_eq!(
            parse(&os(&["list", "--format", "json", "a.7z"])),
            Ok(ArchiveCommand::List {
                file: PathBuf::from("a.7z"),
                format: ListFormat::Json,
            })
        );
        assert!(parse(&os(&["list", "--format", "csv", "a.7z"])).is_err());
    }

    #[test]
    fn extract_needs_archive_and_destination() {
        assert_eq!(
            parse(&os(&["extract", "x.tar.gz", "--to", "out"])),
            Ok(ArchiveCommand::Extract {
                file: PathBuf::from("x.tar.gz"),
                to: PathBuf::from("out"),
                overwrite: OverwritePolicy::Ask,
                only: Vec::new(),
            })
        );
        assert_eq!(
            parse(&os(&[
                "extract",
                "x.zip",
                "--to",
                "o",
                "--skip-existing",
                "--only",
                "a/b"
            ])),
            Ok(ArchiveCommand::Extract {
                file: PathBuf::from("x.zip"),
                to: PathBuf::from("o"),
                overwrite: OverwritePolicy::Skip,
                only: vec!["a/b".into()],
            })
        );
        assert!(
            parse(&os(&[
                "extract",
                "x",
                "--to",
                "o",
                "--overwrite",
                "--skip-existing"
            ]))
            .is_err()
        );
        assert!(parse(&os(&["extract", "x.tar.gz"])).is_err());
        assert!(parse(&os(&["extract", "--to", "out"])).is_err());
        assert!(parse(&os(&["extract", "a", "b", "--to", "out"])).is_err());
    }

    #[test]
    fn create_and_add_need_an_archive_and_files() {
        assert_eq!(
            parse(&os(&["create", "out.7z", "a", "b", "--base", "root"])),
            Ok(ArchiveCommand::Create {
                archive: PathBuf::from("out.7z"),
                files: vec![PathBuf::from("a"), PathBuf::from("b")],
                base: Some(PathBuf::from("root")),
            })
        );
        assert!(parse(&os(&["create", "out.7z"])).is_err());
        assert!(matches!(
            parse(&os(&["add", "out.zip", "c"])),
            Ok(ArchiveCommand::Add { .. })
        ));
    }

    #[test]
    fn test_and_handlers_parse() {
        assert_eq!(
            parse(&os(&["test", "a.zip"])),
            Ok(ArchiveCommand::Test {
                file: PathBuf::from("a.zip"),
            })
        );
        assert_eq!(parse(&os(&["handlers"])), Ok(ArchiveCommand::Handlers));
        assert!(parse(&os(&["handlers", "extra"])).is_err());
    }

    #[test]
    fn missing_or_unknown_subcommands_are_usage_errors() {
        assert_eq!(parse(&os(&[])).unwrap_err().code, crate::error::EXIT_USAGE);
        assert!(parse(&os(&["create", "a.zip"])).is_err());
        assert_eq!(parse(&os(&["--help"])), Ok(ArchiveCommand::Help));
    }
}
