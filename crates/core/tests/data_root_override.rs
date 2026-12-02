//! The process-wide data root sends every per-user path under one folder. This file is its
//! own test binary, so the override never leaks into the other tests.

use std::path::PathBuf;

use timberstat_core::{config, logging, paths, scan_snapshots, workspace::saved};

#[test]
fn every_per_user_path_moves_under_the_override() {
    let root = tempfile::tempdir().unwrap().keep();
    assert!(paths::override_data_root(root.clone()));
    assert!(
        paths::override_data_root(root.clone()),
        "the same root again is fine"
    );
    assert!(!paths::override_data_root(PathBuf::from("elsewhere")));

    assert_eq!(paths::portable_root(), Some(root.clone()));
    assert_eq!(
        config::default_config_path().unwrap(),
        root.join("config.json")
    );
    assert_eq!(config::default_scans_dir().unwrap(), root.join("scans"));
    assert_eq!(scan_snapshots::snapshot_dir(), Some(root.join("scans")));
    assert_eq!(logging::log_dir(), Some(root.join("logs")));
    assert!(saved::default_workspaces_path().unwrap().starts_with(&root));
    let _ = std::fs::remove_dir_all(root);
}
