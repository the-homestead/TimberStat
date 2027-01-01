//! Reopening the kept last scan at launch, and opting out of keeping it.

use std::path::Path;

use gpui_kit::{Entity, TestAppContext};
use timberstat_scan_history::{LastScans, ScanMethod};

use super::render_tests::{fixture, isolate_user_files, new_shell, scan};
use super::{Phase, Shell};
use crate::{history, platform};

/// Keeps a Fast-scan result of `root`, as a finished Fast scan does.
fn keep(root: &Path) -> std::path::PathBuf {
    let provenance = history::new_provenance(ScanMethod::NtfsMft, root);
    let last = LastScans::new(history::store_dir().unwrap());
    let path = last.path(root).unwrap();
    timberstat_scan_history::save_tree_file(&path, &provenance, None, &scan(root)).unwrap();
    path
}

fn launch(cx: &mut TestAppContext, shell: &Entity<Shell>) {
    shell.update(cx, |shell, cx| shell.open_last_scan(cx));
    cx.run_until_parked();
}

/// One test, because the kept scans are shared by every test in this process.
#[gpui_kit::test]
fn the_kept_scan_is_reopened_until_the_user_opts_out(cx: &mut TestAppContext) {
    // Before `keep` asks where scans go: otherwise it writes into the real data folder.
    isolate_user_files();
    let tmp = tempfile::tempdir().unwrap();
    fixture(tmp.path());
    let root = tmp.path().to_path_buf();
    let kept = keep(&root);

    // Test shells keep nothing unless asked, so that walks in other tests leave this file alone.
    let shell = new_shell(cx);
    shell.update(cx, |shell, cx| shell.set_keep_last_scan_in_memory(true, cx));
    launch(cx, &shell);
    cx.read(|cx| {
        let shell = shell.read(cx);
        assert!(shell.tree.is_some());
        assert!(matches!(shell.phase, Phase::Reopened(..)));
        assert_eq!(shell.scan_root.as_deref(), Some(root.as_path()));
        let text = shell.last_scan_status().unwrap();
        assert!(text.contains("just now"), "{text}");
        assert!(text.contains(&root.display().to_string()), "{text}");
    });

    // A finished walk is kept where there is no Fast scan to keep.
    std::fs::remove_file(&kept).unwrap();
    shell.update(cx, |shell, cx| shell.start_walk(root.clone(), cx));
    cx.run_until_parked();
    assert_eq!(kept.exists(), !platform::FAST_NTFS_AVAILABLE);
    keep(&root);

    // Opting out deletes what was kept and says nothing more about its age after a new scan.
    shell.update(cx, |shell, cx| shell.set_keep_last_scan(false, cx));
    assert!(!kept.exists());
    shell.update(cx, |shell, cx| shell.start_walk(root.clone(), cx));
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(shell.read(cx).last_scan_status(), None));

    // With the setting off, a file that turns up anyway is deleted, not opened.
    keep(&root);
    let opted_out = new_shell(cx);
    opted_out.update(cx, |shell, cx| shell.set_keep_last_scan(false, cx));
    keep(&root);
    launch(cx, &opted_out);
    cx.read(|cx| assert!(opted_out.read(cx).tree.is_none()));
    assert!(!kept.exists());

    // A scan started while the kept one is still being read wins.
    keep(&root);
    let busy = new_shell(cx);
    busy.update(cx, |shell, cx| {
        shell.set_keep_last_scan(true, cx);
        shell.open_last_scan(cx);
        shell.start_walk(root.clone(), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let shell = busy.read(cx);
        assert!(matches!(shell.phase, Phase::Walked(..)));
        assert_eq!(shell.last_scan_status(), None);
    });
    std::fs::remove_file(kept).unwrap();
}
