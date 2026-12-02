//! Where saved scan snapshots live. They sit in the per-user data folder, never on a scanned
//! drive, so a snapshot can be taken and compared without writing to the scanned volume.

use std::path::PathBuf;

/// Folder name under the per-user data directory that holds `.tscan` snapshots.
pub const SNAPSHOT_DIR_NAME: &str = "scans";

/// The folder for saved snapshots, e.g. `%LOCALAPPDATA%\TimberStat\data\scans` on Windows.
/// `None` when the platform has no per-user data directory.
pub fn snapshot_dir() -> Option<PathBuf> {
    if let Some(root) = crate::paths::portable_root() {
        return Some(root.join(SNAPSHOT_DIR_NAME));
    }
    directories::ProjectDirs::from("", "", crate::config::APP_NAME)
        .map(|dirs| dirs.data_local_dir().join(SNAPSHOT_DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_sit_under_the_app_data_folder() {
        let dir = snapshot_dir().expect("a per-user data folder on this platform");
        assert!(dir.ends_with(SNAPSHOT_DIR_NAME));
        // The directories crate lowercases the app name on Linux (XDG), keeps it on Windows
        // and macOS, so compare case-insensitively.
        assert!(
            dir.to_string_lossy()
                .to_lowercase()
                .contains(&crate::config::APP_NAME.to_lowercase())
        );
    }
}
