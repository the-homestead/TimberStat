//! Unit tests for the Fast scan request paths and the one-file result format in `fast.rs`.

use super::*;

#[test]
fn drive_paths_become_raw_volume_names() {
    assert_eq!(
        raw_volume_name(Path::new("C:\\")).as_deref(),
        Some("//./C:")
    );
    assert_eq!(raw_volume_name(Path::new("w:/")).as_deref(), Some("//./W:"));
    assert_eq!(raw_volume_name(Path::new("/mnt")), None);
}

#[test]
fn only_drive_volumes_are_accepted_by_the_helper() {
    assert!(valid_volume("//./C:"));
    assert!(valid_volume("//./w:"));
    assert!(!valid_volume("//./C:\\Windows"));
    assert!(!valid_volume("C:"));
    assert!(!valid_volume("//./1:"));
}

#[test]
fn result_files_sit_beside_the_output() {
    let paths = FastPaths::for_this_run();
    assert_eq!(paths.started.with_extension("txt"), paths.output);
}

/// Paths for a test, in a folder unique to this test run.
fn test_paths(name: &str) -> (PathBuf, FastPaths) {
    let dir = std::env::temp_dir().join(format!(
        "timberstat-fast-test-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let base = dir.join("result-1");
    let paths = FastPaths {
        output: base.with_extension("txt"),
        started: base.with_extension("started"),
        progress: base.with_extension("progress"),
    };
    (dir, paths)
}

fn test_summary() -> VolumeSummary {
    VolumeSummary {
        volume: "//./Z:".to_string(),
        files: 2,
        directories: 1,
        logical: 10,
        physical: 16,
        complete: true,
        orphans: 0,
        bad_records: 0,
        read_secs: 0.5,
        total_secs: 0.75,
    }
}

#[test]
fn one_result_file_round_trips_summary_and_tree() {
    let (dir, paths) = test_paths("round-trip");
    let root = timberstat_filesystem::NewEntry::directory(
        std::ffi::OsString::from("root"),
        timberstat_filesystem::Metadata::default(),
    );
    let tree = FileTree::with_root(root);
    save_result(&paths.output, &test_summary(), &tree).unwrap();

    let (summary, read) = read_result(&paths).unwrap();
    assert_eq!(summary.volume, "//./Z:");
    assert_eq!(summary.files, 2);
    assert!(summary.complete);
    let names: Vec<String> = read
        .attached_ids()
        .filter_map(|id| read.node(id))
        .map(|node| node.name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["root".to_string()]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn helper_error_line_is_returned_as_the_failure() {
    let (dir, paths) = test_paths("error-line");
    std::fs::write(&paths.output, "error=access denied on //./Z:\n").unwrap();
    assert_eq!(read_result(&paths).unwrap_err(), "access denied on //./Z:");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn answer_without_tree_marker_is_reported_incomplete() {
    let (dir, paths) = test_paths("no-marker");
    std::fs::write(&paths.output, test_summary().to_text()).unwrap();
    assert_eq!(
        read_result(&paths).unwrap_err(),
        "the helper result was incomplete"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
