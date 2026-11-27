//! Argument parsing for `timberstat-cli archive ...`. Kept apart from `args.rs` to stay small.

use std::{ffi::OsString, path::PathBuf};

use crate::error::{CliError, CliResult};

pub const HELP: &str = "Archive commands (ZIP, 7z, RAR, TAR and compressed TAR, GZIP, BZIP2, XZ, Zstandard)\n\n\
Usage:\n\
  timberstat-cli archive handlers\n\
  timberstat-cli archive list <archive> [--format text|json]\n\
  timberstat-cli archive test <archive>\n\
  timberstat-cli archive extract <archive> --to <dir>\n\n\
Handlers are installed programs (7-Zip, NanaZip, WinRAR, tar, unzip, ...) found on this host.\n\
Nothing is assumed installed: a format without a handler reports which one is missing.\n\
extract writes only inside --to, and only when you run it.\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveCommand {
    Help,
    Handlers,
    List { file: PathBuf, format: ListFormat },
    Test { file: PathBuf },
    Extract { file: PathBuf, to: PathBuf },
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
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--to" {
            to = Some(PathBuf::from(take_value(args, &mut index, "--to")?));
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
    Ok(ArchiveCommand::Extract { file, to })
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
            })
        );
        assert!(parse(&os(&["extract", "x.tar.gz"])).is_err());
        assert!(parse(&os(&["extract", "--to", "out"])).is_err());
        assert!(parse(&os(&["extract", "a", "b", "--to", "out"])).is_err());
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
