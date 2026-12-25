//! `timberstat-cli path add|remove`: puts the program's own folder on the user's PATH, or takes it
//! off. The Windows installer runs it, because NSIS cuts text at 1024 characters and would lose
//! the end of a longer PATH. The installer also tells running programs about the change.

use std::ffi::OsString;

use winreg::{
    RegKey, RegValue,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, RegType},
};

use crate::error::{CliError, CliResult, EXIT_SUCCESS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathEdit {
    Add,
    Remove,
}

pub fn parse(args: &[OsString]) -> CliResult<PathEdit> {
    match args {
        [edit] if edit == "add" => Ok(PathEdit::Add),
        [edit] if edit == "remove" => Ok(PathEdit::Remove),
        _ => Err(CliError::usage("usage: path add|remove")),
    }
}

pub fn run(edit: PathEdit) -> CliResult<u8> {
    let exe = std::env::current_exe().map_err(failed)?;
    let folder = exe
        .parent()
        .and_then(|folder| folder.to_str())
        .ok_or_else(|| CliError::failure("the program's folder has no usable name"))?;
    if folder.contains([';', '%']) {
        return Err(CliError::failure(format!(
            "PATH cannot hold '{folder}': the name has a ';' or '%'"
        )));
    }
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
        .map_err(failed)?;
    // The raw value keeps its type and its unexpanded %NAME% parts.
    let (path, kind) = match key.get_raw_value("Path") {
        Ok(value) => (decode(&value)?, value.vtype),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            (String::new(), RegType::REG_EXPAND_SZ)
        }
        Err(error) => return Err(failed(error)),
    };
    let changed = match edit {
        PathEdit::Add => with(&path, folder),
        PathEdit::Remove => without(&path, folder),
    };
    if let Some(path) = changed {
        let value = RegValue {
            bytes: encode(&path).into(),
            vtype: kind,
        };
        key.set_raw_value("Path", &value).map_err(failed)?;
    }
    Ok(EXIT_SUCCESS)
}

fn failed(error: std::io::Error) -> CliError {
    CliError::failure(format!("could not change PATH: {error}"))
}

/// The value as text. Anything unusual is an error, so PATH is never rewritten from a bad reading.
fn decode(value: &RegValue) -> CliResult<String> {
    let odd = || CliError::failure("PATH was left alone: its stored value is not plain text");
    if !matches!(value.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ) {
        return Err(odd());
    }
    let (units, rest) = value.bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(odd());
    }
    let mut units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    if units.contains(&0) {
        return Err(odd());
    }
    String::from_utf16(&units).map_err(|_| odd())
}

fn encode(path: &str) -> Vec<u8> {
    path.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// Whether a PATH entry names `folder`, whatever its case, quotes or closing backslash.
fn names(entry: &str, folder: &str) -> bool {
    let plain = |text: &str| {
        text.trim()
            .trim_matches('"')
            .trim_end_matches('\\')
            .to_lowercase()
    };
    plain(entry) == plain(folder)
}

/// `path` with `folder` at the end, or `None` when it is already there.
fn with(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|entry| names(entry, folder)) {
        return None;
    }
    let gap = if path.is_empty() || path.ends_with(';') {
        ""
    } else {
        ";"
    };
    Some(format!("{path}{gap}{folder}"))
}

/// `path` without `folder`, every other entry as it was, or `None` when it is not there.
fn without(path: &str, folder: &str) -> Option<String> {
    let kept: Vec<&str> = path
        .split(';')
        .filter(|entry| !names(entry, folder))
        .collect();
    (kept.len() < path.split(';').count()).then(|| kept.join(";"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = r"C:\Users\me\AppData\Local\TimberStat";

    #[test]
    fn adding_keeps_every_other_entry() {
        let long = format!(
            r"%USERPROFILE%\bin;{};C:\Tools\",
            "C:\\Some Folder;".repeat(200)
        );
        assert_eq!(with(&long, HERE), Some(format!("{long};{HERE}")));
        assert_eq!(with(r"C:\a;", HERE), Some(format!(r"C:\a;{HERE}")));
        assert_eq!(with("", HERE), Some(HERE.to_owned()));
    }

    #[test]
    fn adding_twice_changes_nothing() {
        for there in [
            HERE.to_owned(),
            format!(r"C:\a;{}\;C:\b", HERE.to_uppercase()),
            format!("\"{HERE}\";C:\\b"),
        ] {
            assert_eq!(with(&there, HERE), None, "{there}");
        }
    }

    #[test]
    fn removing_undoes_adding() {
        for path in [r"%USERPROFILE%\bin;;C:\Tools\", r"C:\a", "C:\\\u{e9};D:\\b"] {
            let added = with(path, HERE).unwrap();
            assert_eq!(without(&added, HERE), Some(path.to_owned()));
        }
        assert_eq!(without(r"C:\a;C:\TimberStat Tools", HERE), None);
        assert_eq!(without(&format!(r"{HERE}\sub"), HERE), None);
    }

    #[test]
    fn the_stored_value_survives_a_round_trip() {
        let value = |bytes: Vec<u8>, vtype| RegValue {
            bytes: bytes.into(),
            vtype,
        };
        let text = "%A%;C:\\\u{e9}\u{1f332}";
        let read = decode(&value(encode(text), RegType::REG_EXPAND_SZ));
        assert_eq!(read.ok().as_deref(), Some(text));
        assert!(decode(&value(vec![1, 0, 0], RegType::REG_SZ)).is_err());
        assert!(decode(&value(vec![0, 0xd8, 0, 0], RegType::REG_SZ)).is_err());
        assert!(decode(&value(encode(text), RegType::REG_BINARY)).is_err());
    }
}
