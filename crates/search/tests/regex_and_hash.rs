//! `re:`, `pathre:` and `hash:` terms.

use std::collections::HashSet;
use std::ffi::OsString;

use timberstat_filesystem::{EntryKind, FileTree, Metadata, NewEntry, NodeId};
use timberstat_search::{
    HashTerm, Lookups, compile, features, hash_candidates, hash_terms, run, run_with,
};

fn file(name: &str, size: u64) -> NewEntry {
    NewEntry {
        name: OsString::from(name),
        kind: EntryKind::File,
        logical_size: size,
        physical_size: None,
        identity: None,
        hardlink_duplicate: false,
        unreadable: false,
        metadata: Metadata::default(),
    }
}

/// root/{IMG_0001.jpg, img_12.jpeg, notes.txt, cache/{big.bin}}
fn sample() -> (FileTree, [NodeId; 4]) {
    let root = NewEntry::directory(OsString::from("root"), Metadata::default());
    let mut tree = FileTree::with_root(root);
    let a = tree
        .add_child(NodeId::ROOT, file("IMG_0001.jpg", 10))
        .unwrap();
    let b = tree
        .add_child(NodeId::ROOT, file("img_12.jpeg", 20))
        .unwrap();
    let c = tree.add_child(NodeId::ROOT, file("notes.txt", 30)).unwrap();
    let cache = tree
        .add_child(
            NodeId::ROOT,
            NewEntry::directory(OsString::from("cache"), Metadata::default()),
        )
        .unwrap();
    let d = tree.add_child(cache, file("big.bin", 4000)).unwrap();
    tree.roll_up();
    (tree, [a, b, c, d])
}

fn ids(tree: &FileTree, query: &str) -> Vec<NodeId> {
    let expr = compile(query).unwrap().unwrap();
    run(tree, &expr, 0).ids
}

#[test]
fn name_regex_is_case_insensitive_and_anchored_when_asked() {
    let (tree, [a, b, _, _]) = sample();
    assert_eq!(ids(&tree, r#"re:"^img_\d+\.jpe?g$""#), vec![a, b]);
    assert_eq!(ids(&tree, "re:^notes NOT ext:txt"), Vec::<NodeId>::new());
}

#[test]
fn path_regex_reads_the_full_path() {
    let (tree, [_, _, _, d]) = sample();
    let found = ids(&tree, "pathre:cache.big type:file");
    assert_eq!(found, vec![d]);
}

#[test]
fn bad_regex_is_a_parse_error_with_the_reason() {
    let error = compile("re:\"(unclosed\"").unwrap_err();
    assert!(error.to_string().contains("regular expression"), "{error}");
}

#[test]
fn hash_parses_with_and_without_an_algorithm() {
    let expr = compile("hash:MD5=900150983CD24FB0D6963F7D28E17F72 hash:352441c2")
        .unwrap()
        .unwrap();
    assert_eq!(
        hash_terms(&expr),
        vec![
            HashTerm {
                algorithm: Some("md5".into()),
                hex: "900150983cd24fb0d6963f7d28e17f72".into()
            },
            HashTerm {
                algorithm: None,
                hex: "352441c2".into()
            },
        ]
    );
    assert!(features(&expr).hashes);
    assert!(compile("hash:xyz").is_err());
    assert!(
        compile("hash:abc").is_err(),
        "3 digits matches no algorithm"
    );
}

#[test]
fn hash_matches_only_supplied_files_and_candidates_follow_other_terms() {
    let (tree, [a, b, c, d]) = sample();
    let expr = compile("hash:352441c2 size:<100").unwrap().unwrap();
    // Without digests, nothing matches and the result says the data is unknown.
    let none = run(&tree, &expr, 0);
    assert!(none.ids.is_empty() && !none.hashes_known);
    // Candidates: every file the other terms keep. Folders are never candidates.
    assert_eq!(hash_candidates(&tree, &expr, 0, None), vec![a, b, c]);
    let matched: HashSet<NodeId> = [b, d].into_iter().collect();
    let found = run_with(
        &tree,
        &expr,
        0,
        Lookups {
            hashes: Some(&matched),
            ..Lookups::default()
        },
    );
    assert_eq!(found.ids, vec![b], "d is too big for size:<100");
    assert!(found.hashes_known);
}
