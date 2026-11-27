//! End to end: a live tree is exported to the export folder, listed, imported, and rebuilt. The
//! rebuilt tree must match the original, which is what the Import action relies on.

mod common;

use std::{fs, path::PathBuf};

use timberstat_export::{
    ExportFormat, free_export_path, import_scan_json_file, list_json_exports, render_export,
    scan_to_tree, write_atomic,
};

fn sample_tree() -> timberstat_filesystem::FileTree {
    let mut tree = common::tree_with_files(&["a.txt", "b.bin"]);
    let root = tree.root();
    let sub = tree
        .add_child(root, common::directory("sub"))
        .expect("directory accepts a child");
    tree.add_child(sub, common::file("c.dat", 1000))
        .expect("directory accepts a child");
    tree.roll_up();
    tree
}

#[test]
fn exported_json_imports_back_to_the_same_tree() {
    let dir = tempfile::tempdir().unwrap();
    let tree = sample_tree();
    let provenance = common::provenance("D:\\Data");

    let contents = render_export(&tree, &provenance, ExportFormat::Json).unwrap();
    let path = free_export_path(dir.path(), "D-1", ExportFormat::Json).unwrap();
    write_atomic(&path, &contents, false).unwrap();

    let listed = list_json_exports(dir.path()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, path);

    let scan = import_scan_json_file(&listed[0].path).unwrap();
    assert_eq!(scan.provenance.root, PathBuf::from("D:\\Data"));
    let rebuilt = scan_to_tree(&scan).unwrap();

    assert_eq!(rebuilt.len(), tree.len());
    let original_totals = tree.node(tree.root()).unwrap().totals();
    assert_eq!(
        rebuilt.node(rebuilt.root()).unwrap().totals(),
        original_totals
    );
    assert_eq!(original_totals.logical, 42 + 42 + 1000);
}

#[test]
fn a_second_export_gets_a_new_file_and_keeps_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let tree = sample_tree();
    let provenance = common::provenance("D:\\Data");
    let contents = render_export(&tree, &provenance, ExportFormat::Json).unwrap();

    let first = free_export_path(dir.path(), "D-1", ExportFormat::Json).unwrap();
    write_atomic(&first, &contents, false).unwrap();
    let second = free_export_path(dir.path(), "D-1", ExportFormat::Json).unwrap();
    assert_ne!(first, second);
    write_atomic(&second, &contents, false).unwrap();

    assert_eq!(list_json_exports(dir.path()).unwrap().len(), 2);
    assert_eq!(fs::read_to_string(&first).unwrap(), contents);
}

#[test]
fn csv_export_lists_every_entry_and_is_not_importable_as_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let tree = sample_tree();
    let provenance = common::provenance("D:\\Data");
    let csv = render_export(&tree, &provenance, ExportFormat::Csv).unwrap();
    assert!(csv.contains("c.dat"));

    let path = free_export_path(dir.path(), "D-1", ExportFormat::Csv).unwrap();
    write_atomic(&path, &csv, false).unwrap();
    // The Import list only offers .json files, so a CSV never reaches the importer from the GUI.
    assert!(list_json_exports(dir.path()).unwrap().is_empty());
    assert!(import_scan_json_file(&path).is_err());
}
