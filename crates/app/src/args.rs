//! The folder named on the command line: `timberstat <folder>`. The Explorer right-click command
//! starts the app this way.

use std::ffi::OsString;
use std::path::PathBuf;

/// The folder to scan at start, from the arguments after the program name.
pub fn start_folder(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let argument = args
        .into_iter()
        .find(|argument| !argument.is_empty() && !argument.to_string_lossy().starts_with('-'))?;
    let folder = PathBuf::from(repair_root(argument));
    // A path that cannot be resolved is passed on as typed, so the scan can say what is wrong.
    Some(std::path::absolute(&folder).unwrap_or(folder))
}

/// Restores a drive root. `"C:\"` arrives as `C:"` on Windows, because the backslash escapes the
/// closing quote, and a bare `C:` means the current folder of that drive rather than its root.
#[cfg(windows)]
fn repair_root(argument: OsString) -> OsString {
    let Some(text) = argument.to_str() else {
        return argument;
    };
    // Windows names cannot hold a quote, so a closing one is always that escaped backslash.
    if let Some(rest) = text.strip_suffix('"') {
        return format!(r"{rest}\").into();
    }
    match text.as_bytes() {
        [letter, b':'] if letter.is_ascii_alphabetic() => format!(r"{text}\").into(),
        _ => argument,
    }
}

#[cfg(not(windows))]
fn repair_root(argument: OsString) -> OsString {
    argument
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<PathBuf> {
        start_folder(args.iter().map(OsString::from))
    }

    fn absolute(path: &str) -> Option<PathBuf> {
        Some(std::path::absolute(path).unwrap())
    }

    #[test]
    fn no_argument_means_no_folder() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[""]), None);
    }

    #[test]
    fn a_folder_with_spaces_and_unicode_is_kept_whole() {
        let folder = std::env::temp_dir().join("Old photos \u{e9} \u{1f332}");
        assert_eq!(
            start_folder([folder.clone().into_os_string()]),
            Some(folder)
        );
    }

    #[test]
    fn a_relative_folder_is_resolved_from_the_current_one() {
        assert_eq!(parse(&["src"]), absolute("src"));
    }

    #[test]
    fn options_are_not_folders() {
        assert_eq!(parse(&["--unknown"]), None);
        assert_eq!(parse(&["--unknown", "src"]), absolute("src"));
    }

    #[test]
    fn only_the_first_folder_is_taken() {
        assert_eq!(parse(&["src", "other"]), absolute("src"));
    }

    /// `"C:\"` on a command line reaches the program as `C:"`: the backslash escapes the quote.
    #[cfg(windows)]
    #[test]
    fn a_quoted_drive_root_is_repaired() {
        assert_eq!(parse(&["C:\""]), Some(PathBuf::from(r"C:\")));
        assert_eq!(parse(&["C:"]), Some(PathBuf::from(r"C:\")));
    }
}
