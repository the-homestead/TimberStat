//! Extension exclusion, pause/resume, multi-root merge and subtree refresh, end to end
//! against real temporary folders.

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use timberstat_filesystem::{FileTree, NodeId};
use timberstat_scanner::{
    CancelToken, FileSystemScanner, GenericScanner, PauseToken, ScanError, ScanOptions, ScanOutput,
    rescan_subtree, scan_roots,
};

fn write_bytes(path: &Path, len: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, vec![b'x'; len]).unwrap();
}

fn scan(root: &Path, options: &ScanOptions) -> ScanOutput {
    GenericScanner
        .scan(root, options, &CancelToken::new(), &mut |_| {})
        .unwrap()
}

fn child(tree: &FileTree, parent: NodeId, name: &str) -> Option<NodeId> {
    tree.children(parent)
        .find(|id| tree.node(*id).is_some_and(|n| n.name() == name))
}

fn logical_total(tree: &FileTree) -> u64 {
    tree.node(tree.root()).unwrap().totals().logical
}

#[test]
fn excluded_extensions_are_absent_and_not_counted() {
    let dir = tempfile::tempdir().unwrap();
    write_bytes(&dir.path().join("a.tmp"), 10);
    write_bytes(&dir.path().join("b.TXT"), 5);
    write_bytes(&dir.path().join("keep/x.tmp"), 99);
    write_bytes(&dir.path().join("keep/y.log"), 3);
    let options = ScanOptions {
        exclude_extensions: vec!["tmp".to_string()],
        ..ScanOptions::default()
    };
    let mut out = scan(dir.path(), &options);
    out.tree.roll_up();

    assert!(child(&out.tree, out.tree.root(), "a.tmp").is_none());
    let keep = child(&out.tree, out.tree.root(), "keep").expect("folder is still entered");
    assert!(child(&out.tree, keep, "x.tmp").is_none());
    assert!(child(&out.tree, keep, "y.log").is_some());
    assert_eq!(logical_total(&out.tree), 5 + 3);
}

#[test]
fn pause_before_start_holds_the_walk_until_resume() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..20 {
        write_bytes(&dir.path().join(format!("d{i}/f.bin")), 10);
    }
    let pause = PauseToken::new();
    pause.pause();
    let options = ScanOptions {
        pause: pause.clone(),
        ..ScanOptions::default()
    };
    let root = dir.path().to_path_buf();
    let handle = thread::spawn(move || {
        GenericScanner
            .scan(&root, &options, &CancelToken::new(), &mut |_| {})
            .map(|mut out| {
                out.tree.roll_up();
                logical_total(&out.tree)
            })
    });

    thread::sleep(Duration::from_millis(300));
    assert!(!handle.is_finished(), "a paused scan must not complete");
    pause.resume();
    let total = handle.join().unwrap().unwrap();
    assert_eq!(total, 200);
}

#[test]
fn cancel_while_paused_returns_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    write_bytes(&dir.path().join("a/f.bin"), 1);
    let pause = PauseToken::new();
    pause.pause();
    let options = ScanOptions {
        pause,
        ..ScanOptions::default()
    };
    let cancel = CancelToken::new();
    let root = dir.path().to_path_buf();
    let worker_cancel = cancel.clone();
    let handle =
        thread::spawn(move || GenericScanner.scan(&root, &options, &worker_cancel, &mut |_| {}));
    thread::sleep(Duration::from_millis(100));
    cancel.cancel();
    assert!(matches!(handle.join().unwrap(), Err(ScanError::Cancelled)));
}

#[test]
fn multi_root_scan_merges_roots_under_one_synthetic_root() {
    let base = tempfile::tempdir().unwrap();
    let a = base.path().join("alpha");
    let b = base.path().join("beta");
    write_bytes(&a.join("one.bin"), 10);
    write_bytes(&b.join("two.bin"), 20);

    let mut out = scan_roots(
        &GenericScanner,
        &[a.clone(), b.clone()],
        &ScanOptions::default(),
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    out.tree.roll_up();
    let root = out.tree.root();
    assert_eq!(logical_total(&out.tree), 30);
    assert!(child(&out.tree, root, "alpha").is_some());
    assert!(child(&out.tree, root, "beta").is_some());
    assert_eq!(out.report.entries_visited, 2, "one file in each root");
}

#[test]
fn multi_root_rejects_empty_and_overlapping_roots() {
    let base = tempfile::tempdir().unwrap();
    let outer = base.path().to_path_buf();
    let inner = base.path().join("inner");
    fs::create_dir_all(&inner).unwrap();
    let cancel = CancelToken::new();
    let options = ScanOptions::default();

    let empty = scan_roots(&GenericScanner, &[], &options, &cancel, &mut |_| {});
    assert!(matches!(empty, Err(ScanError::NoRoots)));

    let nested = scan_roots(
        &GenericScanner,
        &[outer.clone(), inner.clone()],
        &options,
        &cancel,
        &mut |_| {},
    );
    assert!(matches!(nested, Err(ScanError::OverlappingRoots(_, _))));
    let same: Vec<PathBuf> = vec![inner.clone(), inner];
    assert!(matches!(
        scan_roots(&GenericScanner, &same, &options, &cancel, &mut |_| {}),
        Err(ScanError::OverlappingRoots(_, _))
    ));
}

#[test]
fn subtree_refresh_picks_up_added_and_removed_files() {
    let dir = tempfile::tempdir().unwrap();
    write_bytes(&dir.path().join("keep.bin"), 4);
    write_bytes(&dir.path().join("sub/old.bin"), 100);
    let options = ScanOptions::default();
    let mut out = scan(dir.path(), &options);
    out.tree.roll_up();
    let sub = child(&out.tree, out.tree.root(), "sub").unwrap();
    assert_eq!(logical_total(&out.tree), 104);

    fs::remove_file(dir.path().join("sub/old.bin")).unwrap();
    write_bytes(&dir.path().join("sub/new.bin"), 7);
    rescan_subtree(
        &GenericScanner,
        &mut out.tree,
        sub,
        dir.path(),
        &options,
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(logical_total(&out.tree), 4 + 7);
    assert!(child(&out.tree, sub, "old.bin").is_none());
    assert!(child(&out.tree, sub, "new.bin").is_some());
    assert_eq!(out.tree.node(sub).unwrap().name(), "sub");
}

#[test]
fn subtree_refresh_leaves_the_tree_alone_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    write_bytes(&dir.path().join("sub/old.bin"), 50);
    let options = ScanOptions::default();
    let mut out = scan(dir.path(), &options);
    out.tree.roll_up();
    let sub = child(&out.tree, out.tree.root(), "sub").unwrap();

    // A cancelled refresh must not touch the existing contents.
    let cancel = CancelToken::new();
    cancel.cancel();
    write_bytes(&dir.path().join("sub/extra.bin"), 1);
    let result = rescan_subtree(
        &GenericScanner,
        &mut out.tree,
        sub,
        dir.path(),
        &options,
        &cancel,
        &mut |_| {},
    );
    assert!(matches!(result, Err(ScanError::Cancelled)));
    out.tree.roll_up();
    assert_eq!(logical_total(&out.tree), 50);
    assert!(child(&out.tree, sub, "extra.bin").is_none());

    // A file node is not refreshable.
    write_bytes(&dir.path().join("top.bin"), 2);
    let mut again = scan(dir.path(), &options);
    again.tree.roll_up();
    let top = child(&again.tree, again.tree.root(), "top.bin").unwrap();
    let result = rescan_subtree(
        &GenericScanner,
        &mut again.tree,
        top,
        dir.path(),
        &options,
        &CancelToken::new(),
        &mut |_| {},
    );
    assert!(result.is_err());
}
