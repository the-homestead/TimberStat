//! Where TimberStat keeps its per-user files.
//!
//! Normally config, logs and Fast-scan helper files live in the user's profile
//! (`%APPDATA%` and `%LOCALAPPDATA%`). Portable mode moves them beside the exe: when an
//! empty [`PORTABLE_MARKER`] file sits next to `timberstat.exe`, everything goes under
//! [`PORTABLE_DATA_DIR`] in the same folder, so the program runs from a USB stick or an
//! unzipped folder without touching the profile.

use std::path::{Path, PathBuf};

/// Empty file that switches portable mode on when it sits beside the exe.
pub const PORTABLE_MARKER: &str = "timberstat.portable";

/// Folder beside the exe that holds config, logs and helper files in portable mode.
pub const PORTABLE_DATA_DIR: &str = "data";

/// Data root for an exe that lives in `exe_dir`. `Some(<exe_dir>/data)` when the marker file
/// is present beside it, `None` otherwise. A directory named like the marker does not count.
pub fn portable_root_for(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .join(PORTABLE_MARKER)
        .is_file()
        .then(|| exe_dir.join(PORTABLE_DATA_DIR))
}

/// Portable data root of the running exe, or `None` when portable mode is off or the exe
/// path cannot be read.
pub fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    portable_root_for(exe.parent()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_marker_means_no_portable_root() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(portable_root_for(dir.path()), None);
    }

    #[test]
    fn marker_beside_exe_selects_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(
            portable_root_for(dir.path()),
            Some(dir.path().join(PORTABLE_DATA_DIR))
        );
    }

    #[test]
    fn marker_must_be_a_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(PORTABLE_MARKER)).unwrap();
        assert_eq!(portable_root_for(dir.path()), None);
    }
}
