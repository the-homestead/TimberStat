mod common;

use std::fs;

use common::{find_required, scan, write};
use timberstat_fileops::{apply_create, apply_duplicate};

#[test]
fn duplicate_of_a_folder_mirrors_its_subtree_and_totals_in_memory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    write(root.join("album/a.bin"), &[0u8; 100]);
    write(root.join("album/deep/b.bin"), &[0u8; 40]);
    let mut tree = scan(&root);
    let album = find_required(&tree, &root, "album");
    let before = tree.node(album).unwrap().totals();

    // The disk copy is made by the real duplicate path; the tree follows it.
    let copy_path = timberstat_fileops::duplicate_path(&root.join("album")).unwrap();
    let parent = tree.node(album).unwrap().parent().unwrap();
    let new_top = apply_duplicate(
        &mut tree,
        album,
        copy_path.file_name().unwrap().to_str().unwrap(),
    )
    .expect("duplicate mirrored");

    assert_eq!(tree.node(new_top).unwrap().parent(), Some(parent));
    assert_eq!(tree.node(new_top).unwrap().totals(), before);
    let names: Vec<String> = tree
        .children(new_top)
        .map(|id| tree.node(id).unwrap().name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&"a.bin".to_string()));
    assert!(names.contains(&"deep".to_string()));
    // Disk and memory agree on the copy's contents.
    assert_eq!(fs::read(copy_path.join("deep/b.bin")).unwrap().len(), 40);
}

#[test]
fn created_folder_is_added_empty_and_counted_in_its_parent() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("scan");
    write(root.join("docs/readme.md"), b"hi");
    let mut tree = scan(&root);
    let docs = find_required(&tree, &root, "docs");
    let before = tree.node(docs).unwrap().totals();

    let made = apply_create(&mut tree, docs, "Notes", true).expect("added");
    assert!(tree.node(made).unwrap().kind() == timberstat_filesystem::EntryKind::Directory);
    assert_eq!(tree.children(made).count(), 0);
    let after = tree.node(docs).unwrap().totals();
    assert_eq!(after.directories, before.directories + 1);
    assert_eq!(after.files, before.files);
}
