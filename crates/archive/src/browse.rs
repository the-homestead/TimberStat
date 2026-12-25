//! Browsing model over an archive listing: a virtual folder tree built from the flat entry paths.
//!
//! Handlers list files with their full paths, and often omit the folders above them. Those
//! folders are synthesised here so every file has a parent to browse from. Folder sizes are the
//! sums of everything below them. Nothing here touches the disk or a handler, so it is testable
//! without an installed archive program and has no GUI dependency.

use std::collections::{BTreeMap, HashMap};

use crate::engine::ArchiveListing;
use crate::parse::ParsedEntry;

/// One row of a folder listing: a child file or folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Last path segment, as the archive stores it.
    pub name: String,
    /// Full path inside the archive, without leading or trailing slashes.
    pub path: String,
    pub is_dir: bool,
    /// Original size. For a folder, the sum over everything below it.
    pub size: Option<u64>,
    /// Packed size, with the same rule as `size`.
    pub packed: Option<u64>,
    /// True when the file, or any file below the folder, is encrypted.
    pub encrypted: bool,
    /// Direct children of a folder. Zero for files.
    pub items: usize,
}

/// A breadcrumb step: the label shown and the folder path it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    pub label: String,
    pub path: String,
}

/// Internal node while the tree is being built.
#[derive(Debug, Clone, Default)]
struct Node {
    is_dir: bool,
    size: Option<u64>,
    packed: Option<u64>,
    encrypted: bool,
}

/// Folder tree of one archive. Children of each folder are sorted folders first, then by name,
/// case-insensitively.
#[derive(Debug, Clone, Default)]
pub struct ArchiveTree {
    children: HashMap<String, Vec<Row>>,
    file_count: usize,
    folder_count: usize,
    total_size: Option<u64>,
    total_packed: Option<u64>,
}

impl ArchiveTree {
    /// Builds the tree from a listing the manager produced.
    pub fn from_listing(listing: &ArchiveListing) -> Self {
        Self::from_entries(&listing.entries)
    }

    /// Builds the tree from parsed entries. Entries whose path escapes the archive root (`..`)
    /// or is empty are dropped. A repeated path merges into the first entry.
    pub fn from_entries(entries: &[ParsedEntry]) -> Self {
        let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
        for entry in entries {
            let Some(path) = clean_path(&entry.path) else {
                continue;
            };
            for ancestor in ancestors(&path) {
                nodes.entry(ancestor).or_insert_with(|| Node {
                    is_dir: true,
                    ..Node::default()
                });
            }
            let node = nodes.entry(path).or_default();
            node.is_dir |= entry.directory;
            node.size = node.size.or(entry.size);
            node.packed = node.packed.or(entry.packed);
            node.encrypted |= entry.encrypted;
        }

        // Folder totals: every file adds its sizes to each folder above it.
        let files: Vec<(String, Option<u64>, Option<u64>, bool)> = nodes
            .iter()
            .filter(|(_, node)| !node.is_dir)
            .map(|(path, node)| (path.clone(), node.size, node.packed, node.encrypted))
            .collect();
        for (path, size, packed, encrypted) in &files {
            for ancestor in ancestors(path) {
                if let Some(folder) = nodes.get_mut(&ancestor) {
                    folder.size = add(folder.size, *size);
                    folder.packed = add(folder.packed, *packed);
                    folder.encrypted |= encrypted;
                }
            }
        }

        let mut children: HashMap<String, Vec<Row>> = HashMap::new();
        let mut file_count = 0;
        let mut folder_count = 0;
        let mut total_size = None;
        let mut total_packed = None;
        for (path, node) in &nodes {
            if node.is_dir {
                folder_count += 1;
            } else {
                file_count += 1;
                total_size = add(total_size, node.size);
                total_packed = add(total_packed, node.packed);
            }
            let (parent, name) = split(path);
            children.entry(parent).or_default().push(Row {
                name,
                path: path.clone(),
                is_dir: node.is_dir,
                size: node.size,
                packed: node.packed,
                encrypted: node.encrypted,
                items: 0,
            });
        }
        // Count the direct children of each folder.
        let counts: HashMap<String, usize> = children
            .iter()
            .map(|(folder, rows)| (folder.clone(), rows.len()))
            .collect();
        for rows in children.values_mut() {
            for row in rows.iter_mut().filter(|row| row.is_dir) {
                row.items = counts.get(&row.path).copied().unwrap_or(0);
            }
            rows.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                    .then_with(|| a.name.cmp(&b.name))
            });
        }

        Self {
            children,
            file_count,
            folder_count,
            total_size,
            total_packed,
        }
    }

    /// The rows directly inside `dir` (`""` is the archive root). Unknown folders have no rows.
    pub fn children(&self, dir: &str) -> &[Row] {
        self.children
            .get(dir.trim_matches('/'))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Whether `dir` names a folder in the archive. The root always exists.
    pub fn is_folder(&self, dir: &str) -> bool {
        let dir = dir.trim_matches('/');
        dir.is_empty() || self.children.contains_key(dir)
    }

    pub fn file_count(&self) -> usize {
        self.file_count
    }

    pub fn folder_count(&self) -> usize {
        self.folder_count
    }

    /// Sum of every file's original size, `None` when no file reported one.
    pub fn total_size(&self) -> Option<u64> {
        self.total_size
    }

    /// Sum of every file's packed size, `None` when no file reported one.
    pub fn total_packed(&self) -> Option<u64> {
        self.total_packed
    }
}

/// The folder above `dir`: `"a/b"` gives `"a"`, `"a"` and `""` give `""`.
pub fn parent_of(dir: &str) -> String {
    let dir = dir.trim_matches('/');
    match dir.rfind('/') {
        Some(index) => dir[..index].to_owned(),
        None => String::new(),
    }
}

/// The root and every folder down to `dir`, each with the path it opens.
pub fn breadcrumbs(dir: &str) -> Vec<Crumb> {
    let dir = dir.trim_matches('/');
    let mut crumbs = vec![Crumb {
        label: "Archive root".to_owned(),
        path: String::new(),
    }];
    if dir.is_empty() {
        return crumbs;
    }
    let mut path = String::new();
    for segment in dir.split('/') {
        if !path.is_empty() {
            path.push('/');
        }
        path.push_str(segment);
        crumbs.push(Crumb {
            label: segment.to_owned(),
            path: path.clone(),
        });
    }
    crumbs
}

/// Packed size as a percentage of original size, `packed * 100 / size`. `None` when either size
/// is unknown or the original is zero. Lower is better: 25 means the archive is a quarter the size.
pub fn ratio_percent(packed: Option<u64>, size: Option<u64>) -> Option<f64> {
    match (packed, size) {
        (Some(packed), Some(size)) if size > 0 => Some(packed as f64 * 100.0 / size as f64),
        _ => None,
    }
}

/// `ratio_percent` as text: `"25%"`, or `"-"` when it cannot be worked out.
pub fn ratio_label(packed: Option<u64>, size: Option<u64>) -> String {
    match ratio_percent(packed, size) {
        Some(percent) => format!("{percent:.0}%"),
        None => "-".to_owned(),
    }
}

/// Cleans an entry path into `a/b/c`. Backslashes become slashes, empty and `.` segments are
/// dropped, and any `..` segment rejects the entry. Returns `None` for an empty result.
pub fn clean_path(raw: &str) -> Option<String> {
    let unified = raw.replace('\\', "/");
    let mut segments = Vec::new();
    for segment in unified.split('/') {
        match segment {
            "" | "." => {}
            ".." => return None,
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

/// Every folder above `path`, shallowest first: `"a/b/c"` gives `["a", "a/b"]`.
fn ancestors(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut end = 0;
    while let Some(index) = path[end..].find('/') {
        end += index;
        out.push(path[..end].to_owned());
        end += 1;
    }
    out
}

/// Splits `a/b/c` into its folder `a/b` and name `c`. A top-level name has folder `""`.
fn split(path: &str) -> (String, String) {
    match path.rfind('/') {
        Some(index) => (path[..index].to_owned(), path[index + 1..].to_owned()),
        None => (String::new(), path.to_owned()),
    }
}

/// Adds two optional sizes. Unknown values contribute nothing, and the result is `None` only
/// when neither side is known.
fn add(total: Option<u64>, value: Option<u64>) -> Option<u64> {
    match (total, value) {
        (Some(a), Some(b)) => Some(a.saturating_add(b)),
        (None, Some(b)) => Some(b),
        (a, None) => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: u64, packed: u64) -> ParsedEntry {
        ParsedEntry {
            path: path.to_owned(),
            size: Some(size),
            packed: Some(packed),
            directory: false,
            encrypted: false,
            link: None,
        }
    }

    fn folder(path: &str) -> ParsedEntry {
        ParsedEntry {
            path: path.to_owned(),
            size: None,
            packed: None,
            directory: true,
            encrypted: false,
            link: None,
        }
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn synthesises_folders_missing_from_the_listing() {
        let tree = ArchiveTree::from_entries(&[file("docs/guide/readme.md", 100, 40)]);
        assert_eq!(names(tree.children("")), ["docs"]);
        assert_eq!(names(tree.children("docs")), ["guide"]);
        assert_eq!(names(tree.children("docs/guide")), ["readme.md"]);
        assert!(tree.is_folder("docs/guide"));
        assert!(!tree.is_folder("docs/readme.md"));
        assert_eq!(tree.folder_count(), 2);
        assert_eq!(tree.file_count(), 1);
    }

    #[test]
    fn folders_sort_first_then_by_name_case_insensitively() {
        let tree = ArchiveTree::from_entries(&[
            file("b.txt", 1, 1),
            file("A.txt", 1, 1),
            folder("Zeta"),
            file("alpha/x", 1, 1),
        ]);
        assert_eq!(
            names(tree.children("")),
            ["alpha", "Zeta", "A.txt", "b.txt"]
        );
    }

    #[test]
    fn folder_totals_sum_everything_below_them() {
        let tree = ArchiveTree::from_entries(&[
            file("d/a.bin", 1000, 250),
            file("d/sub/b.bin", 500, 250),
            file("top.bin", 10, 5),
        ]);
        let d = tree
            .children("")
            .iter()
            .find(|row| row.name == "d")
            .expect("folder d");
        assert_eq!(d.size, Some(1500));
        assert_eq!(d.packed, Some(500));
        assert_eq!(d.items, 2);
        assert_eq!(tree.total_size(), Some(1510));
        assert_eq!(tree.total_packed(), Some(505));
    }

    #[test]
    fn unknown_sizes_do_not_invent_totals() {
        let entry = ParsedEntry {
            path: "mystery.dat".to_owned(),
            size: None,
            packed: None,
            directory: false,
            encrypted: true,
            link: None,
        };
        let tree = ArchiveTree::from_entries(&[entry]);
        assert_eq!(tree.total_size(), None);
        assert_eq!(tree.children("")[0].size, None);
        assert!(tree.children("")[0].encrypted);
    }

    #[test]
    fn encryption_flag_bubbles_up_to_folders() {
        let mut secret = file("vault/key.pem", 1, 1);
        secret.encrypted = true;
        let tree = ArchiveTree::from_entries(&[secret]);
        assert!(tree.children("")[0].encrypted);
    }

    #[test]
    fn windows_separators_and_dot_segments_are_cleaned() {
        let tree =
            ArchiveTree::from_entries(&[file(r".\dir\\file.txt", 1, 1), file("/abs/x", 1, 1)]);
        assert_eq!(names(tree.children("")), ["abs", "dir"]);
        assert_eq!(names(tree.children("dir")), ["file.txt"]);
        assert_eq!(tree.children("dir")[0].path, "dir/file.txt");
    }

    #[test]
    fn parent_escapes_and_empty_paths_are_dropped() {
        let tree = ArchiveTree::from_entries(&[
            file("../../etc/passwd", 1, 1),
            file("", 1, 1),
            file("/", 1, 1),
            file("ok.txt", 1, 1),
        ]);
        assert_eq!(names(tree.children("")), ["ok.txt"]);
        assert_eq!(tree.file_count(), 1);
    }

    #[test]
    fn duplicate_paths_merge_without_double_counting() {
        let tree = ArchiveTree::from_entries(&[file("a.txt", 10, 5), file("a.txt", 10, 5)]);
        assert_eq!(tree.children("").len(), 1);
        assert_eq!(tree.file_count(), 1);
    }

    #[test]
    fn unknown_folder_has_no_rows_and_root_always_exists() {
        let tree = ArchiveTree::default();
        assert!(tree.children("nope").is_empty());
        assert!(tree.is_folder(""));
        assert!(tree.is_folder("/"));
        assert!(!tree.is_folder("nope"));
    }

    #[test]
    fn parent_of_walks_up_one_level() {
        assert_eq!(parent_of("a/b/c"), "a/b");
        assert_eq!(parent_of("a"), "");
        assert_eq!(parent_of(""), "");
        assert_eq!(parent_of("/a/b/"), "a");
    }

    #[test]
    fn breadcrumbs_open_each_level() {
        let crumbs = breadcrumbs("a/b");
        let pairs: Vec<(&str, &str)> = crumbs
            .iter()
            .map(|c| (c.label.as_str(), c.path.as_str()))
            .collect();
        assert_eq!(pairs, [("Archive root", ""), ("a", "a"), ("b", "a/b")]);
        assert_eq!(breadcrumbs("").len(), 1);
    }

    #[test]
    fn ratio_is_packed_over_original_as_percent() {
        assert_eq!(ratio_percent(Some(25), Some(100)), Some(25.0));
        assert_eq!(ratio_percent(Some(5), Some(0)), None);
        assert_eq!(ratio_percent(None, Some(100)), None);
        assert_eq!(ratio_label(Some(1), Some(3)), "33%");
        assert_eq!(ratio_label(None, None), "-");
    }
}
