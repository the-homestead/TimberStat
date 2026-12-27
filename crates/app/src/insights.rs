//! Figures for the Heatmap, Timeline and Composition widgets, computed once per focus, basis
//! and tree on a worker. Pure data with no GPUI types, so it tests without a window.
//!
//! - Heatmap: the focused folder's largest children down the side, file age across the top,
//!   bytes in each cell.
//! - Timeline: bytes by the month files were last modified, the last 24 months and older.
//! - Composition: bytes and files by broad category, a size histogram, and the largest files.

use std::collections::HashMap;

use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use crate::explore::{Basis, bytes_of};

/// Age columns of the heatmap, as an upper bound in days. The last column is "older".
pub const AGE_BUCKETS: [(&str, Option<i64>); 8] = [
    ("1 week", Some(7)),
    ("1 month", Some(30)),
    ("3 months", Some(91)),
    ("6 months", Some(182)),
    ("1 year", Some(365)),
    ("2 years", Some(730)),
    ("5 years", Some(1826)),
    ("older", None),
];

/// Rows the heatmap draws: the largest children of the focus.
pub const HEAT_ROWS: usize = 12;
/// Months the timeline draws before folding the rest into "older".
pub const TIMELINE_MONTHS: usize = 24;
/// Largest files kept, for the Largest files list. Composition shows the first few.
pub const TOP_FILES: usize = 1_000;

/// File size classes for the histogram: label and upper bound in bytes (exclusive).
pub const SIZE_CLASSES: [(&str, u64); 8] = [
    ("< 4 KiB", 4 << 10),
    ("< 64 KiB", 64 << 10),
    ("< 1 MiB", 1 << 20),
    ("< 16 MiB", 16 << 20),
    ("< 256 MiB", 256 << 20),
    ("< 1 GiB", 1 << 30),
    ("< 16 GiB", 16 << 30),
    ("≥ 16 GiB", u64::MAX),
];

/// Broad file categories for Composition, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Video,
    Images,
    Audio,
    Documents,
    Archives,
    Code,
    Programs,
    DiskImages,
    Data,
    Other,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Video => "Video",
            Category::Images => "Images",
            Category::Audio => "Audio",
            Category::Documents => "Documents",
            Category::Archives => "Archives",
            Category::Code => "Source code",
            Category::Programs => "Programs and libraries",
            Category::DiskImages => "Disk images and VMs",
            Category::Data => "Databases and data",
            Category::Other => "Other",
        }
    }

    pub fn of_extension(ext: &str) -> Category {
        match ext {
            "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg"
            | "ts" | "m2ts" => Category::Video,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "heic" | "raw"
            | "cr2" | "nef" | "arw" | "dng" | "psd" | "svg" | "ico" | "dds" | "tga" | "exr" => {
                Category::Images
            }
            "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "aiff" => {
                Category::Audio
            }
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
            | "txt" | "md" | "rtf" | "epub" | "csv" => Category::Documents,
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "cab" | "lz4" => {
                Category::Archives
            }
            "rs" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "kt" | "py" | "js" | "tsx"
            | "jsx" | "go" | "rb" | "php" | "lua" | "swift" | "html" | "css" | "scss" | "json"
            | "toml" | "yaml" | "yml" | "xml" | "sh" | "ps1" => Category::Code,
            "exe" | "dll" | "so" | "dylib" | "msi" | "sys" | "lib" | "a" | "o" | "obj" | "pdb"
            | "rlib" | "appimage" | "deb" | "rpm" | "apk" => Category::Programs,
            "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "wim" | "esd" => {
                Category::DiskImages
            }
            "db" | "sqlite" | "sqlite3" | "mdf" | "ldf" | "parquet" | "bin" | "dat" | "pak"
            | "rpf" | "pack" | "idx" | "log" => Category::Data,
            _ => Category::Other,
        }
    }
}

/// One heatmap row: a child of the focus and its bytes per age column, plus "no date".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeatRow {
    pub node: NodeId,
    pub name: String,
    pub cells: [u64; AGE_BUCKETS.len()],
    pub undated: u64,
}

/// One timeline month: `(year, month 1-12)` and the bytes last modified in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Month {
    pub year: i32,
    pub month: u32,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigFile {
    pub node: NodeId,
    pub name: String,
    /// The folder that holds it, as a full path.
    pub folder: String,
    pub bytes: u64,
    /// Unix seconds, when the scan recorded it.
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Insights {
    pub heat: Vec<HeatRow>,
    /// Oldest first; `months[0]` may be the "older" fold when `older` is set.
    pub months: Vec<Month>,
    pub older_bytes: u64,
    pub undated_bytes: u64,
    /// Bytes and files per category, largest first.
    pub categories: Vec<(Category, u64, u64)>,
    /// Files and bytes per size class, in `SIZE_CLASSES` order.
    pub sizes: [(u64, u64); SIZE_CLASSES.len()],
    pub largest: Vec<BigFile>,
    pub files: u64,
    pub bytes: u64,
    /// Some file recorded a modification time. Without one, age views have nothing to draw.
    pub dated: bool,
}

/// Computes every figure under `focus`. `now` is Unix seconds.
pub fn compute(tree: &FileTree, focus: NodeId, basis: Basis, now: i64) -> Insights {
    let mut out = Insights::default();
    let (this_year, this_month) = year_month(now);
    let mut months: HashMap<(i32, u32), (u64, u64)> = HashMap::new();
    let mut categories: HashMap<Category, (u64, u64)> = HashMap::new();

    // Top-level rows: the largest children of the focus. Files directly in the focus share
    // one "(files here)" row so nothing is left out.
    let mut children: Vec<NodeId> = tree.children(focus).collect();
    children.sort_by_key(|id| std::cmp::Reverse(bytes_of(tree, *id, basis)));
    let shown: Vec<NodeId> = children.iter().copied().take(HEAT_ROWS).collect();
    let mut rows: Vec<HeatRow> = shown
        .iter()
        .map(|id| HeatRow {
            node: *id,
            name: tree
                .name(*id)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            cells: [0; AGE_BUCKETS.len()],
            undated: 0,
        })
        .collect();

    for (row_index, top) in children.iter().enumerate() {
        let row = (row_index < rows.len()).then_some(row_index);
        let mut pending = vec![*top];
        while let Some(id) = pending.pop() {
            let Some(node) = tree.node(id) else {
                continue;
            };
            if node.kind() == EntryKind::Directory {
                pending.extend(tree.children(id));
                continue;
            }
            if node.kind() != EntryKind::File {
                continue;
            }
            let bytes = bytes_of(tree, id, basis);
            out.files += 1;
            out.bytes += bytes;
            let name = tree
                .name(id)
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let ext = name
                .rsplit_once('.')
                .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
                .map_or("", |(_, ext)| ext);
            let slot = categories.entry(Category::of_extension(ext)).or_default();
            slot.0 += bytes;
            slot.1 += 1;
            let class = SIZE_CLASSES
                .iter()
                .position(|(_, limit)| node.logical_size() < *limit)
                .unwrap_or(SIZE_CLASSES.len() - 1);
            out.sizes[class].0 += 1;
            out.sizes[class].1 += bytes;
            push_largest(
                &mut out.largest,
                id,
                bytes,
                tree.name(id).unwrap_or_default().to_string_lossy(),
            );
            match node.metadata().modified_unix_secs {
                Some(modified) => {
                    out.dated = true;
                    let days = (now - modified).max(0) / 86_400;
                    let column = AGE_BUCKETS
                        .iter()
                        .position(|(_, limit)| limit.is_some_and(|d| days <= d))
                        .unwrap_or(AGE_BUCKETS.len() - 1);
                    if let Some(row) = row {
                        rows[row].cells[column] += bytes;
                    }
                    let (year, month) = year_month(modified);
                    let back = (this_year - year) * 12 + this_month as i32 - month as i32;
                    if (0..TIMELINE_MONTHS as i32).contains(&back) {
                        let slot = months.entry((year, month)).or_default();
                        slot.0 += bytes;
                        slot.1 += 1;
                    } else if back >= TIMELINE_MONTHS as i32 {
                        out.older_bytes += bytes;
                    }
                }
                None => {
                    out.undated_bytes += bytes;
                    if let Some(row) = row {
                        rows[row].undated += bytes;
                    }
                }
            }
        }
    }
    // Only for the files that made the list: a path per scanned file would be wasted work.
    for file in &mut out.largest {
        file.folder = tree
            .path_of(file.node)
            .and_then(|path| path.parent().map(|parent| parent.display().to_string()))
            .unwrap_or_default();
        file.modified = tree
            .node(file.node)
            .and_then(|node| node.metadata().modified_unix_secs);
    }
    out.heat = rows;
    // Every month in the window, empty ones included, so gaps show as gaps.
    for back in (0..TIMELINE_MONTHS as i32).rev() {
        let total = this_year * 12 + this_month as i32 - 1 - back;
        let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
        let (bytes, files) = months.get(&(year, month)).copied().unwrap_or_default();
        out.months.push(Month {
            year,
            month,
            bytes,
            files,
        });
    }
    let mut categories: Vec<(Category, u64, u64)> = categories
        .into_iter()
        .map(|(category, (bytes, files))| (category, bytes, files))
        .collect();
    categories.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out.categories = categories;
    out
}

fn push_largest(
    list: &mut Vec<BigFile>,
    node: NodeId,
    bytes: u64,
    name: std::borrow::Cow<'_, str>,
) {
    if list.len() == TOP_FILES && list.last().is_some_and(|last| last.bytes >= bytes) {
        return;
    }
    let at = list.partition_point(|item| item.bytes >= bytes);
    list.insert(
        at,
        BigFile {
            node,
            name: name.into_owned(),
            folder: String::new(),
            bytes,
            modified: None,
        },
    );
    list.truncate(TOP_FILES);
}

/// UTC year and month (1-12) of a Unix time.
pub fn year_month(secs: i64) -> (i32, u32) {
    // Civil-from-days (Howard Hinnant), valid for every date this app meets.
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month)
}

pub fn month_label(month: &Month) -> String {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {}", NAMES[(month.month - 1) as usize], month.year % 100)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use timberstat_filesystem::{Metadata, NewEntry};

    const DAY: i64 = 86_400;
    // 2026-06-15 12:00 UTC.
    const NOW: i64 = 1_781_524_800;

    fn file(name: &str, size: u64, modified: Option<i64>) -> NewEntry {
        NewEntry {
            name: OsString::from(name),
            kind: EntryKind::File,
            logical_size: size,
            physical_size: None,
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata {
                modified_unix_secs: modified,
                ..Metadata::default()
            },
        }
    }

    fn sample() -> FileTree {
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("root"),
            Metadata::default(),
        ));
        let videos = tree
            .add_child(
                NodeId::ROOT,
                NewEntry::directory(OsString::from("videos"), Metadata::default()),
            )
            .unwrap();
        tree.add_child(videos, file("a.mp4", 5_000_000_000, Some(NOW - 2 * DAY)))
            .unwrap();
        tree.add_child(videos, file("b.mkv", 1_000, Some(NOW - 400 * DAY)))
            .unwrap();
        tree.add_child(NodeId::ROOT, file("notes.txt", 100, Some(NOW - 40 * DAY)))
            .unwrap();
        tree.add_child(NodeId::ROOT, file("blob", 50, None))
            .unwrap();
        tree.add_child(
            NodeId::ROOT,
            file("old.iso", 10_000, Some(NOW - 3000 * DAY)),
        )
        .unwrap();
        tree.roll_up();
        tree
    }

    #[test]
    fn year_month_matches_known_dates() {
        assert_eq!(year_month(0), (1970, 1));
        assert_eq!(year_month(NOW), (2026, 6));
        assert_eq!(year_month(951_782_400), (2000, 2)); // 2000-02-29
        assert_eq!(year_month(-1), (1969, 12));
    }

    #[test]
    fn categories_sizes_and_largest_cover_every_file() {
        let insights = compute(&sample(), NodeId::ROOT, Basis::Logical, NOW);
        assert_eq!(insights.files, 5);
        assert_eq!(insights.categories[0].0, Category::Video);
        assert_eq!(insights.categories[0].1, 5_000_001_000);
        let counted: u64 = insights.sizes.iter().map(|(files, _)| files).sum();
        assert_eq!(counted, 5);
        assert_eq!(insights.largest[0].name, "a.mp4");
        assert_eq!(insights.largest.len(), 5);
        assert!(
            insights
                .largest
                .windows(2)
                .all(|w| w[0].bytes >= w[1].bytes)
        );
    }

    #[test]
    fn heatmap_puts_bytes_in_the_right_age_column() {
        let insights = compute(&sample(), NodeId::ROOT, Basis::Logical, NOW);
        let videos = insights.heat.iter().find(|r| r.name == "videos").unwrap();
        assert_eq!(videos.cells[0], 5_000_000_000, "2 days old: first column");
        assert_eq!(videos.cells[5], 1_000, "400 days: the 2-year column");
        let blob = insights.heat.iter().find(|r| r.name == "blob").unwrap();
        assert_eq!(blob.undated, 50);
        assert_eq!(insights.undated_bytes, 50);
        assert!(insights.dated);
    }

    #[test]
    fn timeline_has_every_month_and_folds_old_files() {
        let insights = compute(&sample(), NodeId::ROOT, Basis::Logical, NOW);
        assert_eq!(insights.months.len(), TIMELINE_MONTHS);
        let last = insights.months.last().unwrap();
        assert_eq!((last.year, last.month), (2026, 6));
        assert_eq!(last.bytes, 5_000_000_000);
        assert_eq!(
            insights.older_bytes, 10_000,
            "8 years old falls outside 24 months"
        );
        let may = &insights.months[TIMELINE_MONTHS - 2];
        assert_eq!((may.year, may.month, may.bytes), (2026, 5, 100));
    }
}
