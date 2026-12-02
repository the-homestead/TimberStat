//! Which paths may never be deleted, however a scan found them.
//!
//! A leftover is only ever a folder or shortcut that matched a program's name, but a name can
//! match something wrong (a folder called `Windows`, a profile root, a drive). Every deletion
//! passes [`check_deletable`] first, so these rules hold even if a scanner has a bug.

use std::path::{Component, Path, PathBuf};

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
}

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
        if let Some(profile) = &profile {
            protected.push(profile.join("Documents"));
            protected.push(profile.join("Downloads"));
        }

        Self {
            folders,
            start_menus,
            desktops,
            protected,
            system_root,
        }
    }
}

/// Lowercased, forward slashes turned into backslashes, no trailing separator. Windows paths
/// compare this way.
fn canon(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// True for paths that must never be deleted: relative paths, drive roots and top-level folders
/// (fewer than two real name components), the exact protected folders, and anything under the
/// Windows folder.
pub fn is_protected(path: &Path, roots: &Roots) -> bool {
    let names = path
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .count();
    if !path.is_absolute() || names < 2 {
        return true;
    }
    let key = canon(path);
    if roots.protected.iter().any(|root| canon(root) == key) {
        return true;
    }
    if let Some(system) = &roots.system_root {
        let system = canon(system);
        if key == system || key.starts_with(&format!("{system}\\")) {
            return true;
        }
    }
    false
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
}
