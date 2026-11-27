//! Duplicate folders, on-disk reclaim, and the standalone byte compare. Every
//! fixture lives in a temp directory that the test creates and removes.

use std::fs;
use std::path::{Path, PathBuf};

use timberstat_duplicates::{
    Compared, Options, Progress, RunStatus, Stage, compare_files, find_duplicates,
};
use timberstat_fileops::WorkItem;
use timberstat_filesystem::{EntryKind, NodeId};

const KIB: usize = 1024;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, bytes).expect("write fixture");
}

/// Sequential ids so every item has a distinct NodeId.
struct Ids(usize);

impl Ids {
    fn next(&mut self) -> NodeId {
        self.0 += 1;
        NodeId::from_index(self.0).expect("node id")
    }
}

fn file_item(ids: &mut Ids, path: &Path, physical: Option<u64>) -> WorkItem {
    WorkItem {
        id: ids.next(),
        parent: Some(NodeId::ROOT),
        path: path.to_path_buf(),
        kind: EntryKind::File,
        logical: fs::metadata(path).expect("metadata").len(),
        physical,
        identity: None,
    }
}

fn folder_item(ids: &mut Ids, path: &Path, kind: EntryKind) -> WorkItem {
    WorkItem {
        id: ids.next(),
        parent: Some(NodeId::ROOT),
        path: path.to_path_buf(),
        kind,
        logical: 0,
        physical: None,
        identity: None,
    }
}

/// Builds items for every file and directory under `root`, as the engine does.
fn tree_items(root: &Path) -> Vec<WorkItem> {
    let mut ids = Ids(0);
    let mut items = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        items.push(folder_item(&mut ids, &dir, EntryKind::Directory));
        for entry in fs::read_dir(&dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                items.push(file_item(&mut ids, &path, Some(4096)));
            }
        }
    }
    items
}

fn run(items: &[WorkItem]) -> timberstat_duplicates::DuplicateReport {
    let progress = Progress::new();
    let options = Options {
        threads: 2,
        ..Options::default()
    };
    let report = find_duplicates(items, &options, &progress);
    assert_eq!(progress.stage(), Stage::Done);
    report
}

fn folder_names(group: &timberstat_duplicates::DuplicateFolderGroup) -> Vec<String> {
    group
        .members
        .iter()
        .map(|member| {
            member
                .path
                .strip_prefix(root_of(&member.path))
                .unwrap_or(&member.path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// The fixture root is the temp dir; members are stored under it. Returns the
/// part of the path below the `fixture` directory name.
fn root_of(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    let mut seen = false;
    for component in path.components() {
        if seen {
            break;
        }
        out.push(component);
        if component.as_os_str() == "fixture" {
            seen = true;
        }
    }
    out
}

#[test]
fn identical_folders_form_one_group_with_logical_and_on_disk_reclaim() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a/x/one.bin"), &[1u8; 3 * KIB]);
    write(&root.join("a/x/two.bin"), &[2u8; KIB]);
    write(&root.join("b/x/one.bin"), &[1u8; 3 * KIB]);
    write(&root.join("b/x/two.bin"), &[2u8; KIB]);

    let report = run(&tree_items(&root));
    assert_eq!(report.status, RunStatus::Complete);
    // a and b are identical too, so the outer pair is the one reported and
    // a/x, b/x are suppressed as nested duplicates.
    assert_eq!(report.folders.len(), 1, "{:?}", report.folders);
    let group = &report.folders[0];
    assert_eq!(folder_names(group), ["a", "b"]);
    assert_eq!(group.size, 4 * KIB as u64);
    assert_eq!(group.file_count, 2);
    assert_eq!(group.reclaimable(), 4 * KIB as u64);
    assert_eq!(report.folder_reclaimable_total(), 4 * KIB as u64);

    // Each file is 4096 on disk in tree_items, so one copy's folder is 8192.
    let physical = group.physical_reclaim();
    assert!(physical.complete);
    assert_eq!(physical.bytes, 2 * 4096);
}

#[test]
fn folders_with_different_bytes_do_not_match() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    // Same names and sizes, one byte differs.
    write(&root.join("a/f.bin"), &[7u8; 2 * KIB]);
    let mut other = vec![7u8; 2 * KIB];
    other[KIB] = 8;
    write(&root.join("b/f.bin"), &other);

    let report = run(&tree_items(&root));
    assert!(report.folders.is_empty(), "{:?}", report.folders);
    assert!(report.groups.is_empty());
}

#[test]
fn folders_with_different_layout_do_not_match() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a/f.bin"), &[5u8; KIB]);
    write(&root.join("b/g.bin"), &[5u8; KIB]);

    let report = run(&tree_items(&root));
    assert!(report.folders.is_empty(), "{:?}", report.folders);
}

#[test]
fn empty_subfolder_takes_part_in_matching() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a/f.bin"), &[9u8; KIB]);
    write(&root.join("b/f.bin"), &[9u8; KIB]);
    fs::create_dir_all(root.join("a/empty")).expect("mkdir");

    let report = run(&tree_items(&root));
    assert!(
        report.folders.is_empty(),
        "a folder with an extra empty subfolder must not match: {:?}",
        report.folders
    );
}

#[test]
fn zero_byte_files_match_each_other() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a/note.txt"), b"");
    write(&root.join("b/note.txt"), b"");

    let report = run(&tree_items(&root));
    assert_eq!(report.folders.len(), 1, "{:?}", report.folders);
    assert_eq!(folder_names(&report.folders[0]), ["a", "b"]);
    assert_eq!(report.folders[0].reclaimable(), 0);
}

#[test]
fn nested_duplicates_are_reported_once_at_the_outer_level() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a/inner/f.bin"), &[3u8; KIB]);
    write(&root.join("b/inner/f.bin"), &[3u8; KIB]);

    let report = run(&tree_items(&root));
    assert_eq!(report.folders.len(), 1, "{:?}", report.folders);
    assert_eq!(folder_names(&report.folders[0]), ["a", "b"]);
    assert_eq!(report.folder_reclaimable_total(), KIB as u64);
}

#[test]
fn a_link_or_special_entry_keeps_its_folder_out_of_matching() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a/f.bin"), &[4u8; KIB]);
    write(&root.join("b/f.bin"), &[4u8; KIB]);
    let mut items = tree_items(&root);
    let mut ids = Ids(10_000);
    items.push(folder_item(
        &mut ids,
        &root.join("b/link"),
        EntryKind::Symlink,
    ));

    let report = run(&items);
    assert!(report.folders.is_empty(), "{:?}", report.folders);
}

#[test]
fn file_groups_still_report_and_carry_on_disk_size() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a.bin"), &[6u8; 2 * KIB]);
    write(&root.join("b.bin"), &[6u8; 2 * KIB]);
    let mut ids = Ids(0);
    let items = vec![
        file_item(&mut ids, &root.join("a.bin"), Some(8192)),
        file_item(&mut ids, &root.join("b.bin"), Some(4096)),
    ];

    let report = run(&items);
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].reclaimable(), 2 * KIB as u64);
    // Keep the 8 KiB copy, free the 4 KiB copy: at least 4 KiB on disk.
    let physical = report.physical_reclaim_total();
    assert!(physical.complete);
    assert_eq!(physical.bytes, 4096);
}

#[test]
fn unknown_on_disk_size_makes_the_physical_figure_a_lower_bound() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("fixture");
    write(&root.join("a.bin"), &[1u8; KIB]);
    write(&root.join("b.bin"), &[1u8; KIB]);
    write(&root.join("c.bin"), &[1u8; KIB]);
    let mut ids = Ids(0);
    let items = vec![
        file_item(&mut ids, &root.join("a.bin"), Some(4096)),
        file_item(&mut ids, &root.join("b.bin"), None),
        file_item(&mut ids, &root.join("c.bin"), Some(4096)),
    ];

    let report = run(&items);
    let physical = report.physical_reclaim_total();
    assert!(!physical.complete);
    assert_eq!(
        physical.bytes, 4096,
        "sum of known 8192 minus largest known 4096"
    );
}

#[test]
fn compare_files_reports_same_different_and_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let a = dir.path().join("a.bin");
    let b = dir.path().join("b.bin");
    let c = dir.path().join("c.bin");
    write(&a, &[1u8; 3 * KIB]);
    write(&b, &[1u8; 3 * KIB]);
    write(&c, &[1u8; 3 * KIB - 1]);
    let progress = Progress::new();

    assert_eq!(compare_files(&a, &b, &progress).ok(), Some(Compared::Same));
    assert_eq!(
        compare_files(&a, &c, &progress).ok(),
        Some(Compared::Different)
    );

    let missing = dir.path().join("gone.bin");
    let (path, _error) = compare_files(&a, &missing, &progress).expect_err("missing");
    assert_eq!(
        path, missing,
        "the error names the file that could not be read"
    );
}

#[test]
fn compare_files_honours_cancel() {
    let dir = tempfile::tempdir().expect("tempdir");
    let a = dir.path().join("a.bin");
    let b = dir.path().join("b.bin");
    write(&a, &[2u8; KIB]);
    write(&b, &[2u8; KIB]);
    let progress = Progress::new();
    progress.cancel();
    assert_eq!(
        compare_files(&a, &b, &progress).ok(),
        Some(Compared::Cancelled)
    );
}
