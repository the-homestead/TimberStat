//! Scan settings every front end applies the same way. Options are built once from the user's
//! config here, and the same exclusions are applied to a file-table read, so a walk and a Fast
//! scan of one drive report the same tree.

use std::path::{Path, PathBuf};

use timberstat_filesystem::{EntryKind, FileTree, NodeId};
use timberstat_scanner::{
    COMMON_SKIPPED_FOLDERS, COMMON_SKIPPED_PATHS, ScanOptions, is_excluded_extension,
    is_skipped_name,
};

/// Walk options for the folders and file types to leave out (as saved in Settings, see
/// `timberstat_core::config::AppConfig`'s `exclude_paths` and `exclude_extensions`). Pause, thread count and
/// the built-in skipped folders keep their defaults.
pub fn scan_options(
    extensions: &[String],
    folders: &[PathBuf],
    folder_names: &[String],
    threads: usize,
    skip_hidden: bool,
    track_hardlinks: bool,
    skip_common_folders: bool,
) -> ScanOptions {
    let mut options = ScanOptions {
        exclude: folders.to_vec(),
        exclude_extensions: normalize_extensions(extensions),
        threads,
        skip_hidden,
        track_hardlinks,
        skip_common_folders,
        ..ScanOptions::default()
    };
    if skip_common_folders {
        for name in COMMON_SKIPPED_FOLDERS {
            options.skip_names.push(std::ffi::OsString::from(name));
        }
        for path in COMMON_SKIPPED_PATHS {
            let path = PathBuf::from(path);
            if !options.exclude.contains(&path) {
                options.exclude.push(path);
            }
        }
    }
    for name in folder_names {
        let trimmed = name.trim();
        if !trimmed.is_empty()
            && !options
                .skip_names
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            options.skip_names.push(std::ffi::OsString::from(trimmed));
        }
    }
    options
}

/// Extensions as the walk compares them: trimmed, without a leading dot, lowercase, no empty
/// entries and no repeats. `".TMP, log ,"` becomes `["tmp", "log"]`.
pub fn normalize_extensions<S: AsRef<str>>(list: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in list {
        for part in item.as_ref().split(',') {
            let extension = part.trim().trim_start_matches('.').to_ascii_lowercase();
            if !extension.is_empty() && !out.contains(&extension) {
                out.push(extension);
            }
        }
    }
    out
}

/// Removes from `tree` everything `options` would have kept a walk from reading: skipped folder
/// names, excluded paths and excluded file types. For trees read another way (the file table).
/// Totals are rolled up again when anything was removed. A path is built per folder only when
/// path exclusions are set.
pub fn prune_excluded(tree: &mut FileTree, root: &Path, options: &ScanOptions) {
    let paths = !options.exclude.is_empty();
    let mut doomed: Vec<NodeId> = Vec::new();
    let mut pending: Vec<(NodeId, PathBuf)> = vec![(tree.root(), root.to_path_buf())];
    while let Some((dir, dir_path)) = pending.pop() {
        for child in tree.children(dir) {
            let Some(node) = tree.node(child) else {
                continue;
            };
            let name = tree.name(child).unwrap_or(std::ffi::OsStr::new(""));
            let child_path = if paths {
                dir_path.join(name)
            } else {
                PathBuf::new()
            };
            let excluded = is_skipped_name(name, &options.skip_names)
                || (node.kind() == EntryKind::File
                    && is_excluded_extension(name, &options.exclude_extensions))
                || (paths && options.exclude.iter().any(|x| child_path.starts_with(x)));
            if excluded {
                doomed.push(child);
            } else if node.kind() == EntryKind::Directory {
                pending.push((child, child_path));
            }
        }
    }
    for id in &doomed {
        let _ = tree.detach(*id);
    }
    if !doomed.is_empty() {
        tree.roll_up();
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use timberstat_core::config::AppConfig;
    use timberstat_filesystem::{Metadata, NewEntry};

    use super::*;

    fn entry(name: &str, kind: EntryKind, size: u64) -> NewEntry {
        NewEntry {
            name: OsString::from(name),
            kind,
            logical_size: size,
            physical_size: Some(size),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
        }
    }

    #[test]
    fn extensions_are_trimmed_undotted_lowercase_and_unique() {
        assert_eq!(
            normalize_extensions(&[".TMP, log ,", "tmp", " .Bak"]),
            ["tmp", "log", "bak"]
        );
    }

    #[test]
    fn settings_become_walk_options() {
        let config = AppConfig {
            exclude_extensions: vec![".ISO".to_string()],
            exclude_paths: vec![PathBuf::from("C:\\skip")],
            exclude_folder_names: vec!["node_modules".to_string(), " cache ".to_string()],
            scan_threads: 8,
            scan_skip_hidden: true,
            scan_track_hardlinks: false,
            scan_skip_common_folders: false,
            ..AppConfig::default()
        };
        let options = scan_options(
            &config.exclude_extensions,
            &config.exclude_paths,
            &config.exclude_folder_names,
            config.scan_threads as usize,
            config.scan_skip_hidden,
            config.scan_track_hardlinks,
            config.scan_skip_common_folders,
        );
        assert_eq!(options.exclude_extensions, ["iso"]);
        assert_eq!(options.exclude, [PathBuf::from("C:\\skip")]);
        assert_eq!(options.threads, 8);
        assert!(options.skip_hidden);
        assert!(!options.track_hardlinks);
        assert!(!options.skip_common_folders);
        assert!(options.skip_names.iter().any(|name| name == "node_modules"));
        assert!(options.skip_names.iter().any(|name| name == "cache"));
        assert!(!options.skip_names.is_empty(), "built-in skips stay");
        assert!(!options.skip_names.iter().any(|name| name == "$Recycle.Bin"));
    }

    #[test]
    fn common_system_folders_follow_the_platform_lists() {
        let config = AppConfig::default();
        let options = scan_options(
            &config.exclude_extensions,
            &config.exclude_paths,
            &config.exclude_folder_names,
            config.scan_threads as usize,
            config.scan_skip_hidden,
            config.scan_track_hardlinks,
            config.scan_skip_common_folders,
        );
        #[cfg(target_os = "windows")]
        {
            for name in [
                "System Volume Information",
                "$Recycle.Bin",
                "$WinREAgent",
                "Recovery",
                "Config.Msi",
                "PerfLogs",
                "MSOCache",
                "WinSxS",
                "CSC",
            ] {
                assert!(
                    options.skip_names.iter().any(|current| current == name),
                    "missing {name}"
                );
            }
            assert!(
                options
                    .skip_names
                    .iter()
                    .any(|current| current == "System Volume Information")
            );
        }
        #[cfg(target_os = "linux")]
        {
            for name in [".snapshots", "timeshift"] {
                assert!(options.skip_names.iter().any(|current| current == name));
            }
            assert!(
                !options.skip_names.iter().any(|current| current == "dev"),
                "bare dev must not be skipped"
            );
            for path in ["/proc", "/sys", "/dev", "/run", "/mnt", "/media"] {
                assert!(options.exclude.iter().any(|current| current == path));
            }
        }
    }

    #[test]
    fn prune_drops_types_paths_and_skipped_names_then_rolls_up() {
        let mut tree = FileTree::with_root(entry("root", EntryKind::Directory, 0));
        let keep = tree
            .add_child(NodeId::ROOT, entry("keep", EntryKind::Directory, 0))
            .unwrap();
        tree.add_child(keep, entry("a.txt", EntryKind::File, 10))
            .unwrap();
        tree.add_child(keep, entry("b.iso", EntryKind::File, 1000))
            .unwrap();
        let gone = tree
            .add_child(NodeId::ROOT, entry("gone", EntryKind::Directory, 0))
            .unwrap();
        tree.add_child(gone, entry("c.txt", EntryKind::File, 500))
            .unwrap();
        let svi = tree
            .add_child(
                NodeId::ROOT,
                entry("System Volume Information", EntryKind::Directory, 0),
            )
            .unwrap();
        tree.add_child(svi, entry("d.bin", EntryKind::File, 7))
            .unwrap();
        tree.roll_up();

        // Relative paths: starts_with compares components, so this matches on every platform.
        let options = ScanOptions {
            exclude: vec![PathBuf::from("root").join("gone")],
            exclude_extensions: vec!["iso".to_string()],
            ..ScanOptions::default()
        };
        prune_excluded(&mut tree, Path::new("root"), &options);
        let total = tree.node(NodeId::ROOT).unwrap().totals().logical;
        assert_eq!(total, 10, "only a.txt is left");
    }

    #[test]
    fn prune_without_path_exclusions_still_drops_skipped_names() {
        let mut tree = FileTree::with_root(entry("root", EntryKind::Directory, 0));
        let keep = tree
            .add_child(NodeId::ROOT, entry("keep", EntryKind::Directory, 0))
            .unwrap();
        tree.add_child(keep, entry("a.txt", EntryKind::File, 3))
            .unwrap();
        let svi = tree
            .add_child(
                keep,
                entry("system volume information", EntryKind::Directory, 0),
            )
            .unwrap();
        tree.add_child(svi, entry("d.bin", EntryKind::File, 7))
            .unwrap();
        tree.roll_up();
        prune_excluded(&mut tree, Path::new("root"), &ScanOptions::default());
        assert_eq!(tree.node(NodeId::ROOT).unwrap().totals().logical, 3);
    }

    #[test]
    fn prune_with_nothing_to_drop_leaves_the_tree_alone() {
        let mut tree = FileTree::with_root(entry("root", EntryKind::Directory, 0));
        tree.add_child(NodeId::ROOT, entry("a.txt", EntryKind::File, 3))
            .unwrap();
        tree.roll_up();
        prune_excluded(&mut tree, Path::new("root"), &ScanOptions::default());
        assert_eq!(tree.children(NodeId::ROOT).count(), 1);
    }
}
