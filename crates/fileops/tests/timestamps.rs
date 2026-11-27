mod common;

use std::fs::{self, FileTimes};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use common::{base, find_required, scan, write};
use timberstat_fileops::{Collision, Control, TransferKind, execute_transfer, plan_transfer};

const OLD: u64 = 1_500_000_000; // 2017-07-14, far from "now" so a fresh time is obvious

fn set_modified(path: &Path, secs: u64) {
    let when = UNIX_EPOCH + Duration::from_secs(secs);
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(when))
        .unwrap();
}

fn modified_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn copy_keeps_the_source_modified_time_when_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    write(root.join("src/a.txt"), b"data");
    set_modified(&root.join("src/a.txt"), OLD);
    fs::create_dir_all(root.join("dst")).unwrap();

    let tree = scan(&root);
    let src = find_required(&tree, &root, "src/a.txt");
    let mut plan = plan_transfer(
        &tree,
        &[src],
        &base(&root),
        &root.join("dst"),
        TransferKind::Copy,
    )
    .unwrap();
    plan.set_preserve_times(true);
    let report = execute_transfer(plan, Collision::Skip, &Control::new());

    assert!(report.is_complete(), "{}", report.summary());
    assert_eq!(modified_secs(&root.join("dst/a.txt")), OLD);
    assert_eq!(fs::read(root.join("dst/a.txt")).unwrap(), b"data");
}

#[test]
fn copy_without_the_flag_is_dated_now() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    write(root.join("src/a.txt"), b"data");
    set_modified(&root.join("src/a.txt"), OLD);
    fs::create_dir_all(root.join("dst")).unwrap();

    let tree = scan(&root);
    let src = find_required(&tree, &root, "src/a.txt");
    let plan = plan_transfer(
        &tree,
        &[src],
        &base(&root),
        &root.join("dst"),
        TransferKind::Copy,
    )
    .unwrap();
    assert!(!plan.preserve_times());
    let report = execute_transfer(plan, Collision::Skip, &Control::new());

    assert!(report.is_complete(), "{}", report.summary());
    assert!(modified_secs(&root.join("dst/a.txt")) > OLD + 1_000_000);
}

#[test]
fn preserved_time_applies_to_overwrite_replacement_too() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    write(root.join("src/a.txt"), b"new");
    set_modified(&root.join("src/a.txt"), OLD);
    write(root.join("dst/a.txt"), b"old");

    let tree = scan(&root);
    let src = find_required(&tree, &root, "src/a.txt");
    let mut plan = plan_transfer(
        &tree,
        &[src],
        &base(&root),
        &root.join("dst"),
        TransferKind::Copy,
    )
    .unwrap();
    plan.set_preserve_times(true);
    let report = execute_transfer(plan, Collision::Overwrite, &Control::new());

    assert!(report.is_complete(), "{}", report.summary());
    assert_eq!(fs::read(root.join("dst/a.txt")).unwrap(), b"new");
    assert_eq!(modified_secs(&root.join("dst/a.txt")), OLD);
    // The staging file is renamed over the target, so no staging name is left.
    let leftovers: Vec<_> = fs::read_dir(root.join("dst"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers.len(), 1, "{leftovers:?}");
}

/// Folder times need backup semantics on Windows, the same as the executor's own helper.
fn set_dir_modified(path: &Path, secs: u64) {
    let when = UNIX_EPOCH + Duration::from_secs(secs);
    #[cfg(windows)]
    let dir = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000)
            .open(path)
    };
    #[cfg(not(windows))]
    let dir = fs::File::open(path);
    dir.unwrap()
        .set_times(FileTimes::new().set_modified(when))
        .unwrap();
}

#[test]
fn copied_folder_keeps_its_own_modified_time_after_its_children_are_written() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    write(root.join("src/tree/a.txt"), b"a");
    fs::create_dir_all(root.join("dst")).unwrap();
    // Set the folder's time last, after the file inside it exists.
    set_dir_modified(&root.join("src/tree"), OLD);

    let tree = scan(&root);
    let src = find_required(&tree, &root, "src/tree");
    let mut plan = plan_transfer(
        &tree,
        &[src],
        &base(&root),
        &root.join("dst"),
        TransferKind::Copy,
    )
    .unwrap();
    plan.set_preserve_times(true);
    let report = execute_transfer(plan, Collision::Skip, &Control::new());

    assert!(report.is_complete(), "{}", report.summary());
    assert_eq!(fs::read(root.join("dst/tree/a.txt")).unwrap(), b"a");
    assert_eq!(modified_secs(&root.join("dst/tree")), OLD);
}
