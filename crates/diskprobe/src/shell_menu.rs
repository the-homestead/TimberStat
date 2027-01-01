//! The "Scan with TimberStat" command on a folder's right-click menu in Explorer. These are the
//! classic `Directory\shell` keys, for the signed-in user only, so no administrator rights are
//! needed. Windows 11 lists them under "Show more options".

use std::io;
use std::path::Path;

/// Where the signed-in user's file associations live, below `HKEY_CURRENT_USER`.
pub const USER_CLASSES: &str = r"Software\Classes";

/// One string value to write. An empty `name` is the key's default value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub key: String,
    pub name: &'static str,
    pub data: String,
}

/// The values that make up the command, for the app at `exe`, under the classes key `classes`.
pub fn layout(classes: &str, exe: &str) -> Vec<Value> {
    let verb = verb_key(classes);
    let command = format!(r"{verb}\command");
    let value = |key: &str, name, data| Value {
        key: key.to_owned(),
        name,
        data,
    };
    vec![
        value(&verb, "", "Scan with TimberStat".to_owned()),
        value(&verb, "Icon", format!(r#""{exe}",0"#)),
        // Quoted, so a folder with spaces in its name stays one argument.
        value(&command, "", format!(r#""{exe}" "%1""#)),
    ]
}

/// The command's own key. Everything below it belongs to TimberStat, and nothing above it does.
fn verb_key(classes: &str) -> String {
    format!(r"{classes}\Directory\shell\TimberStat.Scan")
}

/// Whether the command is on the menu, whichever copy of the app it opens.
#[cfg(windows)]
pub fn is_added(classes: &str) -> bool {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{}\command", verb_key(classes)))
        .is_ok()
}

/// There is no Explorer menu on this system.
#[cfg(not(windows))]
pub fn is_added(_classes: &str) -> bool {
    false
}

/// Adds the command, or points an existing one at `exe`.
#[cfg(windows)]
pub fn add(classes: &str, exe: &Path) -> io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let exe = exe.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the program's path cannot be written to the registry",
        )
    })?;
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for value in layout(classes, exe) {
        let (key, _) = user.create_subkey(&value.key)?;
        key.set_value(value.name, &value.data)?;
    }
    Ok(())
}

/// Takes the command off only when it opens `exe`. An uninstaller uses this, so it never takes
/// away the command of another copy of the app.
#[cfg(windows)]
pub fn remove_if_opens(classes: &str, exe: &Path) -> io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let command: String = match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{}\command", verb_key(classes)))
        .and_then(|key| key.get_value(""))
    {
        Ok(command) => command,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // The program is the first quoted part, as `layout` writes it.
    match command.split('"').nth(1) {
        Some(registered) if same_program(Path::new(registered), exe) => remove(classes),
        _ => Ok(()),
    }
}

/// Whether two paths name one file, whatever their case, short names or links (Scoop starts the
/// app through its `current` junction). A file that cannot be resolved is compared as written.
#[cfg(windows)]
fn same_program(left: &Path, right: &Path) -> bool {
    let resolved = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_owned())
            .to_string_lossy()
            .to_lowercase()
    };
    resolved(left) == resolved(right)
}

/// There is no Explorer menu on this system.
#[cfg(not(windows))]
pub fn remove_if_opens(_classes: &str, _exe: &Path) -> io::Result<()> {
    Ok(())
}

/// Takes the command off. Succeeds when it is not there.
#[cfg(windows)]
pub fn remove(classes: &str) -> io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(verb_key(classes)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// There is no Explorer menu to add to on this system.
#[cfg(not(windows))]
pub fn add(_classes: &str, _exe: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// There is no Explorer menu to remove from on this system.
#[cfg(not(windows))]
pub fn remove(_classes: &str) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\TimberStat\timberstat.exe";

    #[test]
    fn the_keys_name_the_command_its_icon_and_what_it_runs() {
        let value = |key: &str, name, data: &str| Value {
            key: key.to_owned(),
            name,
            data: data.to_owned(),
        };
        let verb = r"Software\Classes\Directory\shell\TimberStat.Scan";
        assert_eq!(
            layout(USER_CLASSES, EXE),
            [
                value(verb, "", "Scan with TimberStat"),
                value(
                    verb,
                    "Icon",
                    r#""C:\Program Files\TimberStat\timberstat.exe",0"#
                ),
                value(
                    &format!(r"{verb}\command"),
                    "",
                    r#""C:\Program Files\TimberStat\timberstat.exe" "%1""#
                ),
            ]
        );
    }

    /// An uninstall takes its own command and leaves another copy's.
    #[cfg(windows)]
    #[test]
    fn only_the_copy_being_removed_takes_its_command() {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        struct Scratch(String);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
            }
        }
        let scratch = Scratch(format!(
            r"Software\TimberStatTestMenuOwner{}",
            std::process::id()
        ));
        let classes = format!(r"{}\Classes", scratch.0);
        let folder = tempfile::tempdir().expect("scratch folder");
        let mine = folder.path().join("timberstat.exe");
        std::fs::write(&mine, b"").expect("a program to name");
        let other = Path::new(EXE);

        remove_if_opens(&classes, &mine).expect("nothing to remove");

        add(&classes, other).expect("add the other copy");
        remove_if_opens(&classes, &mine).expect("leave it");
        assert!(is_added(&classes), "another copy's command stays");

        // Windows names do not differ by case.
        let shouting = mine.to_str().expect("unicode path").to_uppercase();
        add(&classes, Path::new(&shouting)).expect("add my own");
        remove_if_opens(&classes, &mine).expect("remove it");
        assert!(!is_added(&classes), "its own command goes");
    }

    /// Writes under a throwaway key, never the real classes, and deletes it afterwards.
    #[cfg(windows)]
    #[test]
    fn adding_then_removing_leaves_the_neighbours_alone() {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        struct Scratch(String);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
            }
        }

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let scratch = Scratch(format!(
            r"Software\TimberStatTestMenu{}",
            std::process::id()
        ));
        let classes = format!(r"{}\Classes", scratch.0);
        let other = format!(r"{classes}\Directory\shell\Other");
        hkcu.create_subkey(&other).expect("neighbour key");
        let verb = format!(r"{classes}\Directory\shell\TimberStat.Scan");

        assert!(!is_added(&classes), "nothing added yet");
        add(&classes, Path::new(EXE)).expect("add");
        assert!(is_added(&classes));
        add(&classes, Path::new(EXE)).expect("adding twice");
        assert!(hkcu.open_subkey(&verb).is_ok(), "the command was added");
        for value in layout(&classes, EXE) {
            let key = hkcu.open_subkey(&value.key).expect("written key");
            let data: String = key.get_value(value.name).expect("written value");
            assert_eq!(data, value.data);
        }

        remove(&classes).expect("remove");
        assert!(hkcu.open_subkey(&verb).is_err(), "the command is gone");
        assert!(hkcu.open_subkey(&other).is_ok(), "the neighbour stays");
        assert!(!is_added(&classes));
        remove(&classes).expect("removing twice");
    }
}
