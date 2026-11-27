//! Live snapshots: the walk hands partly built trees to a hook, and the finished scan is the same
//! as a plain walk.

use std::{fs, time::Duration};

use timberstat_scanner::{
    Cadence, CancelToken, FileSystemScanner, LiveHook, ScanProgress, scan_live,
};

fn fixture(files_per_dir: u64, dirs: u64) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    for d in 0..dirs {
        let sub = dir.path().join(format!("dir{d:02}"));
        fs::create_dir(&sub).expect("subdir");
        for f in 0..files_per_dir {
            fs::write(sub.join(format!("f{f}.bin")), vec![0u8; 100]).expect("file");
        }
    }
    dir
}

#[test]
fn on_folder_snapshots_arrive_with_rolled_up_totals() {
    let dir = fixture(3, 6);
    let cancel = CancelToken::new();
    let mut sizes: Vec<u64> = Vec::new();
    let mut progress = |_: ScanProgress| {};
    let mut snapshot = |tree: &mut timberstat_filesystem::FileTree| {
        sizes.push(tree.node(tree.root()).expect("root").totals().logical);
    };
    let hook = LiveHook {
        cadence: Cadence::OnFolder {
            min_gap: Duration::ZERO,
        },
        snapshot: &mut snapshot,
    };
    let out = scan_live(
        dir.path(),
        &timberstat_scanner::ScanOptions::default(),
        &cancel,
        &mut progress,
        hook,
    )
    .expect("scan");

    let final_total = out
        .tree
        .node(out.tree.root())
        .expect("root")
        .totals()
        .logical;
    assert_eq!(final_total, 6 * 3 * 100, "finished scan keeps every byte");
    assert!(
        !sizes.is_empty(),
        "at least one folder completion snapshots"
    );
    assert!(
        sizes.windows(2).all(|pair| pair[0] <= pair[1]),
        "snapshots only grow: {sizes:?}"
    );
    assert!(sizes.iter().all(|size| *size <= final_total));
}

#[test]
fn no_snapshot_without_a_hook_changes_nothing() {
    let dir = fixture(2, 3);
    let cancel = CancelToken::new();
    let mut progress = |_: ScanProgress| {};
    let out = timberstat_scanner::GenericScanner
        .scan(
            dir.path(),
            &timberstat_scanner::ScanOptions::default(),
            &cancel,
            &mut progress,
        )
        .expect("plain scan");
    assert_eq!(
        out.tree
            .node(out.tree.root())
            .expect("root")
            .totals()
            .logical,
        600
    );
}
