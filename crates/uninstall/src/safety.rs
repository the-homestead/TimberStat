//! Which paths may never be deleted, however a scan found them.
//!
//! A leftover is only ever a folder or shortcut that matched a program's name, but a name can
//! match something wrong (a folder called `Windows`, a profile root, a drive). Every deletion
//! passes [`check_deletable`] first, so these rules hold even if a scanner has a bug.

use std::path::{Component, Path, PathBuf, Prefix};

/// The locations a scan looks in, plus the ones that must never be removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    /// Folders whose direct children are checked for a name match.
    pub folders: Vec<PathBuf>,
    /// Start Menu program folders. Matched two levels deep.
    pub start_menus: Vec<PathBuf>,
    /// Desktop folders. Matched for shortcut files only.
    pub desktops: Vec<PathBuf>,
    /// Exact folders that are never deleted, even though their children may be.
    pub protected: Vec<PathBuf>,
    /// The Windows folder. Nothing under it is ever deleted.
    pub system_root: Option<PathBuf>,
    /// The user's own folders (Documents, Desktop, Pictures...) and everything under them. A
    /// program installed inside one is never offered for removal, because its other files may be
    /// the user's.
    pub user_folders: Vec<PathBuf>,
}

/// Shared folders inside each Program Files folder that belong to Windows or to many programs.
const SHARED_IN_PROGRAM_FILES: &[&str] = &[
    "Common Files",
    "Internet Explorer",
    "ModifiableWindowsApps",
    "Windows Defender",
    "Windows NT",
    "WindowsApps",
    "WindowsPowerShell",
];
const SHARED_IN_PROGRAM_DATA: &[&str] = &[
    "Microsoft",
    r"Microsoft\Windows",
    "Package Cache",
    "Packages",
];
const SHARED_IN_LOCAL: &[&str] = &[
    "Microsoft",
    r"Microsoft\Windows",
    "Packages",
    "Programs",
    "Temp",
];
const SHARED_IN_ROAMING: &[&str] = &["Microsoft", r"Microsoft\Windows"];
/// The user's own folders.
const SHARED_IN_PROFILE: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Music",
    "Videos",
    "Favorites",
    "Saved Games",
    "OneDrive",
    r"AppData\LocalLow",
];

impl Roots {
    /// Roots from the current user's environment: profile, AppData, ProgramData, Program Files.
    pub fn from_env() -> Self {
        let var = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| !path.as_os_str().is_empty())
        };
        let local = var("LOCALAPPDATA");
        let roaming = var("APPDATA");
        let program_data = var("PROGRAMDATA");
        let program_files = var("PROGRAMFILES");
        let program_files_x86 = var("PROGRAMFILES(X86)");
        let program_files_64 = var("PROGRAMW6432");
        let profile = var("USERPROFILE");
        let public = var("PUBLIC");
        let system_root = var("SYSTEMROOT");
        let drive = var("SYSTEMDRIVE")
            .map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy().trim_end_matches('\\'))));

        let mut folders: Vec<PathBuf> = [
            local.clone(),
            local.as_ref().map(|l| l.join("Programs")),
            roaming.clone(),
            program_data.clone(),
            program_files.clone(),
            program_files_x86.clone(),
            program_files_64.clone(),
        ]
        .into_iter()
        .flatten()
        .filter(|path| path.is_dir())
        .collect();
        folders.sort();
        folders.dedup();

        let start_menus: Vec<PathBuf> = [roaming.as_ref(), program_data.as_ref()]
            .into_iter()
            .flatten()
            .map(|root| root.join(r"Microsoft\Windows\Start Menu\Programs"))
            .filter(|path| path.is_dir())
            .collect();

        let desktops: Vec<PathBuf> = [
            profile.as_ref().map(|p| p.join("Desktop")),
            public.as_ref().map(|p| p.join("Desktop")),
        ]
        .into_iter()
        .flatten()
        .filter(|path| path.is_dir())
        .collect();

        let shared: Vec<PathBuf> = [
            (&program_files, SHARED_IN_PROGRAM_FILES),
            (&program_files_x86, SHARED_IN_PROGRAM_FILES),
            (&program_files_64, SHARED_IN_PROGRAM_FILES),
            (&program_data, SHARED_IN_PROGRAM_DATA),
            (&local, SHARED_IN_LOCAL),
            (&roaming, SHARED_IN_ROAMING),
            (&profile, SHARED_IN_PROFILE),
        ]
        .into_iter()
        .filter_map(|(root, names)| Some((root.as_ref()?, names)))
        .flat_map(|(root, names)| names.iter().map(|name| root.join(name)))
        .collect();

        let mut protected: Vec<PathBuf> = [
            drive,
            system_root.clone(),
            program_files,
            program_files_x86,
            program_files_64,
            program_data,
            local,
            roaming,
            profile.clone(),
            profile
                .as_ref()
                .and_then(|p| p.parent().map(Path::to_path_buf)),
            public,
        ]
        .into_iter()
        .flatten()
        .collect();
        protected.extend(start_menus.iter().cloned());
        protected.extend(desktops.iter().cloned());
        protected.extend(shared);
        protected.extend(var("OneDrive"));
        // A profile or Documents folder that was moved is reached through a link; protect the
        // place it leads to as well.
        let resolved: Vec<PathBuf> = protected
            .iter()
            .filter_map(|path| std::fs::canonicalize(path).ok())
            .collect();
        protected.extend(resolved);

        let mut user_folders: Vec<PathBuf> = profile
            .iter()
            .flat_map(|home| SHARED_IN_PROFILE.iter().map(move |name| home.join(name)))
            .collect();
        user_folders.extend(var("OneDrive"));
        let resolved_user: Vec<PathBuf> = user_folders
            .iter()
            .filter_map(|path| std::fs::canonicalize(path).ok())
            .collect();
        user_folders.extend(resolved_user);

        Self {
            folders,
            start_menus,
            desktops,
            protected,
            system_root,
            user_folders,
        }
    }
}

/// One spelling per path, for comparing: lowercased, backslashes only, no `\\?\` prefix, no empty
/// parts, and no trailing dots or spaces in a name, which Windows ignores.
fn canon(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let (share, rest) = if let Some(rest) = text.strip_prefix(r"\\?\unc\") {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        (false, rest)
    } else if let Some(rest) = text.strip_prefix(r"\\") {
        (true, rest)
    } else {
        (false, text.as_str())
    };
    let parts: Vec<&str> = rest
        .split('\\')
        .map(|part| part.trim_end_matches(['.', ' ']))
        .filter(|part| !part.is_empty())
        .collect();
    format!("{}{}", if share { r"\\" } else { "" }, parts.join("\\"))
}

/// True when `inner` is a folder or file somewhere below `outer`. Both are [`canon`] forms.
fn is_below(inner: &str, outer: &str) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.starts_with('\\'))
}

/// True when the path is a protected folder, holds one, or lies in the Windows folder.
fn hits_protected(key: &str, roots: &Roots) -> bool {
    let covers = |root: &Path| {
        let root = canon(root);
        root == key || is_below(&root, key)
    };
    roots.protected.iter().any(|root| covers(root))
        || roots
            .system_root
            .as_deref()
            .is_some_and(|system| covers(system) || is_below(key, &canon(system)))
}

/// True for spellings no scan produces and that can name something other than they seem to:
/// `..`, device paths such as `\\.\C:`, and file streams such as `Folder:$DATA`.
fn is_odd_spelling(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::ParentDir => true,
        Component::Prefix(prefix) => {
            matches!(prefix.kind(), Prefix::DeviceNS(_) | Prefix::Verbatim(_))
        }
        Component::Normal(name) => cfg!(windows) && name.to_string_lossy().contains(':'),
        _ => false,
    })
}

/// True for paths that must never be deleted: relative paths, drive roots and top-level folders
/// (fewer than two real name components), the protected folders and every folder that holds one,
/// and anything under the Windows folder. The place a link or a short `PROGRA~1` name leads to
/// is checked as well as the path as written.
pub fn is_protected(path: &Path, roots: &Roots) -> bool {
    let names = path
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .count();
    if !path.is_absolute() || names < 2 || is_odd_spelling(path) {
        return true;
    }
    hits_protected(&canon(path), roots)
        || std::fs::canonicalize(path)
            .is_ok_and(|resolved| hits_protected(&canon(&resolved), roots))
}

/// True when `path` is `folder` itself or lies inside it, compared the way the protection rules
/// compare folders.
pub fn lies_within(path: &Path, folder: &Path) -> bool {
    let root = canon(folder);
    let key = canon(path);
    key == root || is_below(&key, &root)
}

/// True when `path`, or the place it leads to through a link, is one of the user's own folders or
/// lies inside one.
pub fn is_user_data(path: &Path, roots: &Roots) -> bool {
    let resolved = std::fs::canonicalize(path).ok();
    roots.user_folders.iter().any(|folder| {
        lies_within(path, folder) || resolved.as_deref().is_some_and(|r| lies_within(r, folder))
    })
}

/// `Ok` when `path` may be deleted under these roots, otherwise the reason it may not.
pub fn check_deletable(path: &Path, roots: &Roots) -> Result<(), String> {
    if is_protected(path, roots) {
        Err("protected location; TimberStat will not delete it".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Roots {
        Roots {
            protected: vec![
                PathBuf::from(r"C:\Program Files"),
                PathBuf::from(r"C:\Users\me"),
            ],
            system_root: Some(PathBuf::from(r"C:\Windows")),
            ..Roots::default()
        }
    }

    #[test]
    fn refuses_drive_roots_top_level_and_relative_paths() {
        let roots = roots();
        assert!(is_protected(Path::new(r"C:\"), &roots));
        assert!(is_protected(Path::new(r"C:\Foo"), &roots));
        assert!(is_protected(Path::new(r"Foo\Bar"), &roots));
    }

    #[test]
    fn refuses_exact_protected_folders_and_anything_under_windows() {
        let roots = roots();
        assert!(is_protected(Path::new(r"c:\program files\"), &roots));
        assert!(is_protected(Path::new(r"C:\Users\me"), &roots));
        assert!(is_protected(Path::new(r"C:\Windows"), &roots));
        assert!(is_protected(
            Path::new(r"C:\Windows\System32\x.dll"),
            &roots
        ));
    }

    #[cfg(windows)]
    #[test]
    fn allows_ordinary_program_folders() {
        let roots = roots();
        assert!(!is_protected(Path::new(r"C:\Program Files\Widget"), &roots));
        assert!(!is_protected(
            Path::new(r"C:\Users\me\AppData\Local\Widget"),
            &roots
        ));
        assert!(check_deletable(Path::new(r"C:\Program Files\Widget"), &roots).is_ok());
        assert!(check_deletable(Path::new(r"C:\Windows"), &roots).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn refuses_other_spellings_of_protected_folders() {
        let roots = roots();
        for path in [
            r"C:\Program Files\Widget\..\..\Users\me",
            r"\\?\C:\Windows\System32",
            r"\\?\C:\Users\me",
            r"\\.\C:\Users\me\x",
            r"\\?\GLOBALROOT\Device\HarddiskVolume3\Users\me",
            r"C:\Windows.\System32",
            r"C:\Users\me. ",
            r"C:/Windows/System32",
            r"C:\Users\me::$INDEX_ALLOCATION",
        ] {
            assert!(is_protected(Path::new(path), &roots), "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn refuses_a_folder_that_holds_a_protected_one() {
        let roots = Roots {
            protected: vec![PathBuf::from(r"C:\Users\me\AppData\Local")],
            ..Roots::default()
        };
        assert!(is_protected(Path::new(r"C:\Users\me\AppData"), &roots));
        assert!(!is_protected(Path::new(r"C:\Users\me\App"), &roots));
    }

    #[cfg(windows)]
    #[test]
    fn the_real_shared_folders_are_protected() {
        let roots = Roots::from_env();
        let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
        for path in [
            var("PROGRAMFILES").join("Common Files"),
            var("PROGRAMFILES").join("WindowsApps"),
            var("PROGRAMDATA").join("Microsoft"),
            var("USERPROFILE").join("AppData"),
            var("LOCALAPPDATA").join("Temp"),
            var("USERPROFILE").join("Pictures"),
        ] {
            assert!(is_protected(&path, &roots), "{}", path.display());
        }
        for path in [
            var("PROGRAMFILES").join("TimberStat test widget"),
            var("LOCALAPPDATA").join("TimberStat test widget"),
            var("PROGRAMDATA").join("TimberStat test widget"),
        ] {
            assert!(!is_protected(&path, &roots), "{}", path.display());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_link_to_a_protected_folder_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = temp.path().join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .output()
            .unwrap();
        assert!(made.status.success());
        let roots = Roots {
            protected: vec![std::fs::canonicalize(&real).unwrap()],
            ..Roots::default()
        };
        assert!(is_protected(&link, &roots));
    }
}
