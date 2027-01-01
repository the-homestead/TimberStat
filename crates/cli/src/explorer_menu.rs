//! `timberstat-cli explorer-menu add|remove`: puts "Scan with TimberStat" on a folder's
//! right-click menu in Explorer, or takes it off, for the signed-in user.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use timberstat_diskprobe::shell_menu;

use crate::error::{CliError, CliResult, EXIT_SUCCESS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuEdit {
    Add,
    Remove,
}

pub fn parse(args: &[OsString]) -> CliResult<MenuEdit> {
    match args {
        [edit] if edit == "add" => Ok(MenuEdit::Add),
        [edit] if edit == "remove" => Ok(MenuEdit::Remove),
        _ => Err(CliError::usage("usage: explorer-menu add|remove")),
    }
}

/// The app next to this program. The menu opens the app, not the CLI.
fn app_beside(cli: &Path) -> Option<PathBuf> {
    Some(cli.with_file_name("timberstat.exe")).filter(|app| app.is_file())
}

pub fn run(edit: MenuEdit) -> CliResult<u8> {
    let done = match edit {
        MenuEdit::Add => {
            let cli = std::env::current_exe().map_err(failed)?;
            let app = app_beside(&cli).ok_or_else(|| {
                CliError::failure("timberstat.exe was not found beside timberstat-cli.exe")
            })?;
            shell_menu::add(shell_menu::USER_CLASSES, &app)
        }
        MenuEdit::Remove => shell_menu::remove(shell_menu::USER_CLASSES),
    };
    done.map_err(failed)?;
    Ok(EXIT_SUCCESS)
}

fn failed(error: std::io::Error) -> CliError {
    CliError::failure(format!("could not change the Explorer menu: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn add_and_remove_are_the_only_edits() {
        assert_eq!(parse(&words(&["add"])).ok(), Some(MenuEdit::Add));
        assert_eq!(parse(&words(&["remove"])).ok(), Some(MenuEdit::Remove));
        for wrong in [&[][..], &["on"], &["add", "more"]] {
            let error = parse(&words(wrong)).expect_err("refused");
            assert_eq!(error.code, crate::error::EXIT_USAGE, "{wrong:?}");
        }
    }

    #[test]
    fn the_app_is_taken_from_the_folder_of_the_cli() {
        let folder = tempfile::tempdir().unwrap();
        let cli = folder.path().join("timberstat-cli.exe");
        assert_eq!(app_beside(&cli), None, "no app there yet");
        let app = folder.path().join("timberstat.exe");
        std::fs::write(&app, b"").unwrap();
        assert_eq!(app_beside(&cli), Some(app));
    }
}
