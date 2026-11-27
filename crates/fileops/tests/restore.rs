//! Restore from the Recycle Bin. Every test uses a fake bin folder inside a temp
//! dir, so the real Recycle Bin is never written to.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use timberstat_fileops::{BinItem, Control, FailureReason, execute_restore_with};
use trash::TrashItem;

/// Moves `root/rel` into the fake bin and returns the item the bin would list.
/// The bin entry is named by its id, as the real bin names its entries.
fn send_to_fake_bin(root: &Path, bin: &Path, rel: &str, id: &str) -> BinItem {
    let original = root.join(rel);
    fs::create_dir_all(bin).unwrap();
    fs::rename(&original, bin.join(id)).unwrap();
    let name: OsString = original.file_name().unwrap().to_os_string();
    BinItem::from(TrashItem {
        id: OsString::from(id),
        name,
        original_parent: original.parent().unwrap().to_path_buf(),
        time_deleted: 1_800_000_000,
    })
}

/// A restore call that moves the entry back out of the fake bin, like the bin does.
fn restore_from(bin: PathBuf) -> impl Fn(&TrashItem) -> Result<(), trash::Error> {
    move |item| fs::rename(bin.join(&item.id), item.original_path()).map_err(trash::into_unknown)
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn restores_selected_items_to_their_original_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    let bin = tmp.path().join("fake-bin");
    write(&root.join("a.txt"), b"aaa");
    write(&root.join("dir/b.txt"), b"bb");
    let a = send_to_fake_bin(&root, &bin, "a.txt", "id-a");
    let b = send_to_fake_bin(&root, &bin, "dir/b.txt", "id-b");

    let report = execute_restore_with(&[a, b], &Control::new(), &restore_from(bin.clone()));

    assert!(report.is_complete(), "summary: {}", report.summary());
    assert_eq!(report.total, 2);
    assert_eq!(report.restored.len(), 2);
    assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"aaa");
    assert_eq!(fs::read(root.join("dir/b.txt")).unwrap(), b"bb");
    assert!(!bin.join("id-a").exists(), "restored items leave the bin");
    assert!(!bin.join("id-b").exists());
}

#[test]
fn never_overwrites_an_existing_entry_and_keeps_it_in_the_bin() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    let bin = tmp.path().join("fake-bin");
    write(&root.join("a.txt"), b"old");
    let a = send_to_fake_bin(&root, &bin, "a.txt", "id-a");
    write(&root.join("a.txt"), b"new file at the same path");

    let calls = Cell::new(0);
    let restore = restore_from(bin.clone());
    let counting = |item: &TrashItem| {
        calls.set(calls.get() + 1);
        restore(item)
    };
    let report = execute_restore_with(&[a], &Control::new(), &counting);

    assert_eq!(calls.get(), 0, "restore must not be called on a conflict");
    assert!(report.restored.is_empty());
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].reason, FailureReason::Conflict);
    assert_eq!(report.failures[0].path, root.join("a.txt"));
    assert_eq!(
        fs::read(root.join("a.txt")).unwrap(),
        b"new file at the same path",
        "the existing file is untouched"
    );
    assert_eq!(
        fs::read(bin.join("id-a")).unwrap(),
        b"old",
        "bin item is kept"
    );
}

#[test]
fn bin_failure_is_reported_per_path_and_other_items_still_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    let bin = tmp.path().join("fake-bin");
    write(&root.join("good.txt"), b"g");
    write(&root.join("bad.txt"), b"b");
    let good = send_to_fake_bin(&root, &bin, "good.txt", "id-good");
    let bad = send_to_fake_bin(&root, &bin, "bad.txt", "id-bad");

    let restore = restore_from(bin.clone());
    let refuse_bad = |item: &TrashItem| {
        if item.name == "bad.txt" {
            return Err(trash::into_unknown("bin refused the item"));
        }
        restore(item)
    };
    let report = execute_restore_with(&[good, bad], &Control::new(), &refuse_bad);

    assert_eq!(report.restored, vec![root.join("good.txt")]);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].path, root.join("bad.txt"));
    assert_eq!(report.failures[0].reason, FailureReason::RecycleBin);
    assert!(!report.is_complete());
    assert!(
        report
            .summary()
            .starts_with("Partial: 1 of 2 items restored, 1 failed")
    );
    assert!(root.join("good.txt").exists());
    assert!(!root.join("bad.txt").exists());
}

#[test]
fn cancelled_before_start_restores_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    let bin = tmp.path().join("fake-bin");
    write(&root.join("a.txt"), b"a");
    write(&root.join("b.txt"), b"b");
    let a = send_to_fake_bin(&root, &bin, "a.txt", "id-a");
    let b = send_to_fake_bin(&root, &bin, "b.txt", "id-b");
    let control = Control::new();
    control.cancel();

    let report = execute_restore_with(&[a, b], &control, &restore_from(bin.clone()));

    assert!(report.restored.is_empty());
    assert_eq!(report.not_attempted, 2);
    assert!(report.cancelled);
    assert!(report.summary().contains("cancelled"));
    assert!(bin.join("id-a").exists() && bin.join("id-b").exists());
    assert!(!root.join("a.txt").exists());
}

#[test]
fn two_bin_items_for_one_original_path_restore_only_the_first() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    let bin = tmp.path().join("fake-bin");
    write(&root.join("a.txt"), b"first");
    let first = send_to_fake_bin(&root, &bin, "a.txt", "id-1");
    write(&root.join("a.txt"), b"second");
    let second = send_to_fake_bin(&root, &bin, "a.txt", "id-2");

    let report = execute_restore_with(
        &[first, second],
        &Control::new(),
        &restore_from(bin.clone()),
    );

    assert_eq!(report.restored, vec![root.join("a.txt")]);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].reason, FailureReason::Conflict);
    assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"first");
    assert_eq!(fs::read(bin.join("id-2")).unwrap(), b"second");
}

/// Reads the real Recycle Bin. Read-only, so it is ignored by default; run with
/// `cargo test -p timberstat-fileops --test restore -- --ignored`.
#[test]
#[ignore = "reads the real Recycle Bin; read-only"]
fn lists_the_real_recycle_bin_read_only() {
    let items = timberstat_fileops::list_recycle_bin().expect("bin listing");
    let sorted = items
        .windows(2)
        .all(|pair| pair[0].original_path() <= pair[1].original_path());
    assert!(sorted, "listing is sorted by original path");
    println!("bin items listed: {}", items.len());
}
