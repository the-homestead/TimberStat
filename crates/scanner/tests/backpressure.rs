//! Bounded-queue behaviour of the generic scanner under load.
//!
//! The walk passes directories through two bounded queues. These tests drive a wide
//! tree (thousands of directories, so thousands of listings) through few listing
//! threads, which keeps both queues full for most of the walk. Each scan runs on its
//! own thread with a deadline: a deadlock fails the test instead of hanging the run.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use timberstat_filesystem::NodeId;
use timberstat_scanner::{
    CancelToken, FileSystemScanner, GenericScanner, ScanError, ScanOptions, ScanOutput,
    ScanProgress,
};

const GROUPS: usize = 30;
const DIRS_PER_GROUP: usize = 50;
const FILES_PER_DIR: usize = 3;
const FILE_BYTES: usize = 10;
const DEADLINE: Duration = Duration::from_secs(120);

/// `root/gNN/dNN/` leaf directories, each holding `FILES_PER_DIR` small files.
fn build_wide_tree(root: &Path) {
    for group in 0..GROUPS {
        for dir in 0..DIRS_PER_GROUP {
            let leaf = root.join(format!("g{group:02}")).join(format!("d{dir:02}"));
            fs::create_dir_all(&leaf).unwrap();
            for file in 0..FILES_PER_DIR {
                let mut handle = fs::File::create(leaf.join(format!("f{file}.bin"))).unwrap();
                handle.write_all(&[b'x'; FILE_BYTES]).unwrap();
            }
        }
    }
}

fn leaf_dirs() -> usize {
    GROUPS * DIRS_PER_GROUP
}

/// Runs `job` on its own thread and fails if it has not returned by `DEADLINE`.
fn run_with_deadline<F>(name: &str, job: F) -> Result<ScanOutput, ScanError>
where
    F: FnOnce() -> Result<ScanOutput, ScanError> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(job());
    });
    match rx.recv_timeout(DEADLINE) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => panic!(
            "{name}: scan did not finish within {DEADLINE:?}; the bounded queues may have deadlocked"
        ),
        Err(RecvTimeoutError::Disconnected) => panic!("{name}: scan thread panicked"),
    }
}

fn scan_wide(root: PathBuf, threads: usize) -> Result<ScanOutput, ScanError> {
    let options = ScanOptions {
        threads,
        ..ScanOptions::default()
    };
    GenericScanner.scan(&root, &options, &CancelToken::new(), &mut |_| {})
}

#[test]
fn saturated_queues_keep_every_entry_at_each_thread_count() {
    let dir = tempfile::tempdir().unwrap();
    build_wide_tree(dir.path());

    // One listing thread is the tightest case: the queue depth is only 2.
    for threads in [1, 2, 4, 8] {
        let root = dir.path().to_path_buf();
        let out = run_with_deadline(&format!("threads={threads}"), move || {
            scan_wide(root, threads)
        })
        .expect("scan should succeed under load");

        let totals = out.tree.node(NodeId::ROOT).unwrap().totals();
        let files = (GROUPS * DIRS_PER_GROUP * FILES_PER_DIR) as u64;
        assert_eq!(totals.files, files, "threads={threads}: file count");
        assert_eq!(
            totals.logical,
            files * FILE_BYTES as u64,
            "threads={threads}: logical bytes"
        );
        // Root, each group, and each leaf directory.
        assert_eq!(
            totals.directories,
            (1 + GROUPS + leaf_dirs()) as u64,
            "threads={threads}: directory count"
        );
        assert!(totals.complete, "threads={threads}: walk must be complete");
        assert!(
            out.report.issues.is_empty(),
            "threads={threads}: no issues expected"
        );
    }
}

#[test]
fn repeated_saturated_runs_are_stable() {
    // Thread timing differs run to run; repeat the tightest case to shake out races.
    let dir = tempfile::tempdir().unwrap();
    build_wide_tree(dir.path());
    let expected = (GROUPS * DIRS_PER_GROUP * FILES_PER_DIR) as u64;

    for run in 0..5 {
        let root = dir.path().to_path_buf();
        let out = run_with_deadline(&format!("run {run}"), move || scan_wide(root, 2))
            .expect("scan should succeed");
        let totals = out.tree.node(NodeId::ROOT).unwrap().totals();
        assert_eq!(totals.files, expected, "run {run}: file count");
    }
}

#[test]
fn cancel_while_queues_are_full_returns_without_hanging() {
    // Cancelling from the progress callback lands mid-walk, while the result queue is
    // full and workers may be parked on send. The walk must still wind down cleanly.
    let dir = tempfile::tempdir().unwrap();
    build_wide_tree(dir.path());

    let root = dir.path().to_path_buf();
    let result = run_with_deadline("cancel", move || {
        let options = ScanOptions {
            threads: 2,
            ..ScanOptions::default()
        };
        let cancel = CancelToken::new();
        let trigger = cancel.clone();
        let mut progress = move |_: ScanProgress| trigger.cancel();
        GenericScanner.scan(&root, &options, &cancel, &mut progress)
    });

    assert!(
        matches!(result, Err(ScanError::Cancelled)),
        "a cancelled walk must report Cancelled, got {:?}",
        result.as_ref().map(|_| "a tree")
    );
}
