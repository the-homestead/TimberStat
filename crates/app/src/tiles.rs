//! Nested treemap layout (WizTree style): each folder is a box that holds its children,
//! and every child is sized by its logical size. Pure geometry over the scanned tree, so
//! it tests without a window.

use timberstat_filesystem::{FileTree, NodeId};

use crate::{
    explore::{self, Basis, Child},
    layout::Rect,
    partition::{self, Algorithm},
};

/// One folder or file in the nested treemap. `rect` is in the unit square of the box this
/// tile sits in: for a top tile the whole board, for a child its folder's content area (the
/// folder minus its name strip and padding). `share` is the tile's fraction of the focus.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub node: NodeId,
    pub name: String,
    pub bytes: u64,
    pub is_dir: bool,
    pub rect: Rect,
    pub share: f64,
    pub children: Vec<Tile>,
    /// Items folded into this tile because each was too small to draw usefully. 0 for a real
    /// file or folder. A folded tile's `node` is the folder that holds them, so opening it
    /// shows them.
    pub more: u32,
    /// The drive's free space, drawn beside the focused folder's contents on a drive root.
    pub free: bool,
    /// The folder has a name strip, and its children sit inside the strip and padding. A
    /// folder too small for one draws its children across its whole box.
    pub header: bool,
    /// What the tile holds, for colouring by kind. Worked out once per layout.
    pub kind: Option<crate::kinds::Kind>,
    /// Last modification, for colouring by age. `None` for folders and unknown times.
    pub modified: Option<i64>,
}

/// The board in pixels, so the layout can keep every tile readable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Board {
    pub w: f64,
    pub h: f64,
    /// A folder's name strip.
    pub header: f64,
    /// Gap between a folder's edge and its contents.
    pub pad: f64,
    /// Tiles smaller than this on either side are not drawn: they would not show as more than
    /// a speck. Everything larger is drawn, down to single files.
    pub min_px: f64,
}

/// How far the nesting goes and how much is drawn.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Which size sets each tile's area.
    pub basis: Basis,
    /// Levels of folders drawn, the focused folder's children being level one.
    pub depth: u32,
    /// Children drawn per folder; the rest are folded into one "more" tile.
    pub children: usize,
    /// Items covering less than this share of the focused folder are folded into one "more"
    /// tile, so every folder's box is filled and nothing is drawn too small to use.
    pub min_share: f64,
    /// How each folder's children are tiled inside its box.
    pub algorithm: Algorithm,
    /// The board in pixels. `None` lays out in a unit box with no name strips (CSV export).
    pub board: Option<Board>,
}

/// Lays out the children of `focus` as nested tiles inside a box `aspect` wide and 1 high
/// (or the pixel board in `limits`).
pub fn nested(files: &FileTree, focus: NodeId, aspect: f64, limits: Limits) -> Vec<Tile> {
    nested_with_free(files, focus, aspect, limits, None)
}

/// [`nested`], with the drive's free bytes drawn as their own tile beside the contents.
pub fn nested_with_free(
    files: &FileTree,
    focus: NodeId,
    aspect: f64,
    limits: Limits,
    free: Option<u64>,
) -> Vec<Tile> {
    let (w, h) = match limits.board {
        Some(board) => (board.w, board.h),
        None => (aspect, 1.0),
    };
    place(
        files,
        focus,
        (w, h),
        limits,
        limits.depth,
        1.0,
        free.filter(|f| *f > 0),
    )
}

fn place(
    files: &FileTree,
    parent: NodeId,
    (box_w, box_h): (f64, f64),
    limits: Limits,
    depth_left: u32,
    parent_share: f64,
    free: Option<u64>,
) -> Vec<Tile> {
    let all: Vec<Child> = explore::children(files, parent, limits.basis)
        .into_iter()
        .filter(|child| child.bytes > 0)
        .collect();
    if (all.is_empty() && free.is_none()) || box_w <= 0.0 || box_h <= 0.0 {
        return Vec::new();
    }
    // Largest first. In the CSV export (no board) the tail folds into one "more" row; on the
    // board every item is drawn.
    let total: f64 =
        all.iter().map(|child| child.bytes as f64).sum::<f64>() + free.unwrap_or(0) as f64;
    let mut keep = if limits.board.is_some() {
        all.len()
    } else {
        all.iter()
            .enumerate()
            .take_while(|(index, child)| {
                *index < limits.children
                    && parent_share * child.bytes as f64 / total >= limits.min_share
            })
            .count()
            .max(1)
            .min(all.len())
    };
    // Folding one item would only rename it.
    if all.len() - keep == 1 {
        keep = all.len();
    }
    let min_px = limits.board.map_or(0.0, |board| board.min_px);
    let boxes = partition::lay_out(
        limits.algorithm,
        &values_for(&all, keep, free),
        Rect {
            x: 0.0,
            y: 0.0,
            w: box_w,
            h: box_h,
        },
        limits.depth - depth_left,
    );
    let folded = &all[keep..];
    let folded_bytes: u64 = folded.iter().map(|child| child.bytes).sum();
    let unit = |placed: &Rect| Rect {
        x: placed.x / box_w,
        y: placed.y / box_h,
        w: placed.w / box_w,
        h: placed.h / box_h,
    };

    let mut out = Vec::new();
    let mut boxes = boxes.into_iter();
    for (child, placed) in all[..keep].iter().zip(boxes.by_ref()) {
        let rect = unit(&placed);
        let share = parent_share * rect.area();
        // A speck: too small to see, so it is not drawn (its folder's colour shows there).
        if rect.area() <= 0.0 || placed.w < min_px || placed.h < min_px {
            continue;
        }
        // A name strip where one fits; otherwise the children use the whole box.
        let header = limits.board.is_some_and(|board| {
            child.is_dir && placed.h >= board.header * 2.0 && placed.w >= 48.0
        });
        let inner = match limits.board {
            Some(board) if header => (
                placed.w - 2.0 * board.pad,
                placed.h - board.header - board.pad,
            ),
            _ => (placed.w, placed.h),
        };
        let room = inner.0.min(inner.1) >= min_px.max(1e-9);
        let children = if child.is_dir && depth_left > 1 && room {
            place(
                files,
                child.node,
                inner,
                limits,
                depth_left - 1,
                share,
                None,
            )
        } else {
            Vec::new()
        };
        let mut tile = Tile {
            node: child.node,
            name: child.name.clone(),
            bytes: child.bytes,
            is_dir: child.is_dir,
            rect,
            share,
            children,
            more: 0,
            free: false,
            header,
            kind: crate::kinds::display_kind(files, child.node),
            modified: (!child.is_dir)
                .then(|| files.node(child.node))
                .flatten()
                .and_then(|node| node.metadata().modified_unix_secs),
        };
        collapse_chain(&mut tile);
        out.push(tile);
    }
    if !folded.is_empty()
        && let Some(placed) = boxes.next()
    {
        let rect = unit(&placed);
        if rect.area() > 0.0 {
            out.push(Tile {
                node: parent,
                name: if folded.len() == 1 {
                    "1 more item".to_owned()
                } else {
                    format!("{} more items", folded.len())
                },
                bytes: folded_bytes,
                is_dir: false,
                rect,
                share: parent_share * rect.area(),
                children: Vec::new(),
                more: folded.len() as u32,
                free: false,
                header: false,
                kind: None,
                modified: None,
            });
        }
    }
    if let (Some(bytes), Some(placed)) = (free, boxes.next()) {
        let rect = unit(&placed);
        out.push(Tile {
            node: parent,
            name: "Free space".to_owned(),
            bytes,
            is_dir: false,
            rect,
            share: parent_share * rect.area(),
            children: Vec::new(),
            more: 0,
            free: true,
            header: false,
            kind: None,
            modified: None,
        });
    }
    out
}

/// Layout values: the kept children, the folded tail as one value, then free space.
fn values_for(all: &[Child], keep: usize, free: Option<u64>) -> Vec<f64> {
    let mut values: Vec<f64> = all[..keep].iter().map(|child| child.bytes as f64).collect();
    let folded: u64 = all[keep..].iter().map(|child| child.bytes).sum();
    if keep < all.len() {
        values.push(folded as f64);
    }
    if let Some(free) = free {
        values.push(free as f64);
    }
    values
}

/// A folder whose only content is one folder is drawn as one box named `outer / inner`, so a
/// chain such as `GTA / GTA6` does not spend a name strip per level.
fn collapse_chain(tile: &mut Tile) {
    while tile.children.len() == 1 && tile.children[0].is_dir && tile.children[0].more == 0 {
        let only = tile.children.remove(0);
        tile.name = format!("{} / {}", tile.name, only.name);
        tile.node = only.node;
        tile.children = only.children;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use timberstat_scanner::{CancelToken, FileSystemScanner, GenericScanner, ScanOptions};

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
    }

    fn sample() -> (tempfile::TempDir, FileTree) {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("big/inner/x.bin"), 5000);
        write(&dir.path().join("big/y.bin"), 1000);
        write(&dir.path().join("mid.bin"), 900);
        write(&dir.path().join("small.bin"), 100);
        let tree = GenericScanner
            .scan(
                dir.path(),
                &ScanOptions::default(),
                &CancelToken::new(),
                &mut |_| {},
            )
            .unwrap()
            .tree;
        (dir, tree)
    }

    const ALL: Limits = Limits {
        board: None,
        depth: 3,
        children: 100,
        min_share: 0.0,
        basis: Basis::Logical,
        algorithm: Algorithm::Squarify,
    };

    #[test]
    fn top_level_tiles_cover_the_box_by_size() {
        let (_dir, tree) = sample();
        let tiles = nested(&tree, NodeId::ROOT, 2.0, ALL);
        let total: f64 = tiles.iter().map(|tile| tile.share).sum();
        assert!((total - 1.0).abs() < 1e-9, "shares sum to {total}");
        let big = tiles.iter().find(|tile| tile.name == "big").unwrap();
        assert!((big.share - 6000.0 / 7000.0).abs() < 1e-9);
        for tile in &tiles {
            assert!(tile.rect.x >= -1e-9 && tile.rect.x + tile.rect.w <= 1.0 + 1e-9);
            assert!(tile.rect.y >= -1e-9 && tile.rect.y + tile.rect.h <= 1.0 + 1e-9);
        }
    }

    #[test]
    fn folders_hold_their_children_inside_their_box() {
        let (_dir, tree) = sample();
        let tiles = nested(&tree, NodeId::ROOT, 2.0, ALL);
        let big = tiles.iter().find(|tile| tile.name == "big").unwrap();
        assert!(big.is_dir);
        let child_share: f64 = big.children.iter().map(|tile| tile.share).sum();
        assert!(
            (child_share - big.share).abs() < 1e-9,
            "children fill their folder: {child_share} vs {}",
            big.share
        );
        for child in &big.children {
            assert!(child.rect.x >= -1e-9 && child.rect.x + child.rect.w <= 1.0 + 1e-9);
            assert!(child.rect.y >= -1e-9 && child.rect.y + child.rect.h <= 1.0 + 1e-9);
        }
        let inner = big
            .children
            .iter()
            .find(|tile| tile.name == "inner")
            .unwrap();
        assert_eq!(
            inner.children.len(),
            1,
            "the nesting reaches the file inside"
        );
        assert!(inner.children[0].children.is_empty());
    }

    #[test]
    fn depth_limit_stops_the_nesting() {
        let (_dir, tree) = sample();
        let shallow = Limits { depth: 1, ..ALL };
        let tiles = nested(&tree, NodeId::ROOT, 2.0, shallow);
        assert!(tiles.iter().all(|tile| tile.children.is_empty()));
    }

    #[test]
    fn small_items_fold_into_one_tile_and_the_box_stays_full() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("big.bin"), 10_000);
        for index in 0..20 {
            write(&dir.path().join(format!("tiny{index:02}.bin")), 10);
        }
        let tree = GenericScanner
            .scan(
                dir.path(),
                &ScanOptions::default(),
                &CancelToken::new(),
                &mut |_| {},
            )
            .unwrap()
            .tree;
        let cut = Limits {
            min_share: 0.01,
            ..ALL
        };
        let tiles = nested(&tree, NodeId::ROOT, 2.0, cut);
        assert_eq!(tiles.len(), 2, "big.bin and one folded tile: {tiles:?}");
        let more = tiles.iter().find(|tile| tile.more > 0).unwrap();
        assert_eq!(more.more, 20);
        assert_eq!(more.bytes, 200);
        assert_eq!(more.node, NodeId::ROOT, "opening it opens the folder");
        let covered: f64 = tiles.iter().map(|tile| tile.share).sum();
        assert!((covered - 1.0).abs() < 1e-9, "no gaps: {covered}");
    }

    #[test]
    fn one_small_item_is_not_folded_alone() {
        let (_dir, tree) = sample();
        let cut = Limits {
            min_share: 0.1,
            ..ALL
        };
        let tiles = nested(&tree, NodeId::ROOT, 2.0, cut);
        assert!(tiles.iter().all(|tile| tile.more == 0));
        assert!(tiles.iter().any(|tile| tile.name == "small.bin"));
    }

    #[test]
    fn a_folder_holding_only_a_folder_is_drawn_once() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("outer/inner/a.bin"), 600);
        write(&dir.path().join("outer/inner/b.bin"), 400);
        write(&dir.path().join("other.bin"), 100);
        let tree = GenericScanner
            .scan(
                dir.path(),
                &ScanOptions::default(),
                &CancelToken::new(),
                &mut |_| {},
            )
            .unwrap()
            .tree;
        let tiles = nested(&tree, NodeId::ROOT, 2.0, ALL);
        let outer = tiles
            .iter()
            .find(|tile| tile.name.starts_with("outer"))
            .unwrap();
        assert_eq!(outer.name, "outer / inner");
        assert_eq!(outer.children.len(), 2, "inner's files sit directly inside");
    }

    #[test]
    fn on_a_pixel_board_every_item_is_drawn_and_the_drive_gets_free_space() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("huge/a.bin"), 900_000);
        for index in 0..40 {
            write(
                &dir.path().join(format!("folder{index:02}/x.bin")),
                2_000 + index * 50,
            );
        }
        let tree = GenericScanner
            .scan(
                dir.path(),
                &ScanOptions::default(),
                &CancelToken::new(),
                &mut |_| {},
            )
            .unwrap()
            .tree;
        let board = Board {
            w: 800.0,
            h: 500.0,
            header: 18.0,
            pad: 3.0,
            min_px: 2.0,
        };
        let limits = Limits {
            board: Some(board),
            ..ALL
        };
        let tiles = nested_with_free(&tree, NodeId::ROOT, 1.0, limits, Some(300_000));
        assert!(
            tiles.iter().all(|tile| tile.more == 0),
            "nothing is folded on the board"
        );
        let folders = tiles
            .iter()
            .filter(|tile| tile.name.starts_with("folder"))
            .count();
        assert_eq!(folders, 40, "every small folder is drawn");
        let free = tiles.iter().find(|tile| tile.free).unwrap();
        assert_eq!(free.bytes, 300_000);
        let covered: f64 = tiles.iter().map(|tile| tile.share).sum();
        assert!((covered - 1.0).abs() < 1e-9, "no gaps: {covered}");
    }
}

#[cfg(test)]
mod timing {
    use std::ffi::OsString;

    use super::*;
    use timberstat_filesystem::{EntryKind, Metadata, NewEntry};

    /// Layout cost on a large tree: `cargo test -p timberstat-app layout_time -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn layout_time_on_a_million_files() {
        let mut tree = FileTree::with_root(NewEntry::directory(
            OsString::from("root"),
            Metadata::default(),
        ));
        for d in 0..1000u64 {
            let folder = tree
                .add_child(
                    NodeId::ROOT,
                    NewEntry::directory(OsString::from(format!("d{d}")), Metadata::default()),
                )
                .unwrap();
            for f in 0..1000u64 {
                let entry = NewEntry {
                    name: OsString::from(format!("f{f}.bin")),
                    kind: EntryKind::File,
                    logical_size: 1 + (d * 7919 + f * 104_729) % 100_000,
                    physical_size: None,
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    metadata: Metadata::default(),
                };
                tree.add_child(folder, entry).unwrap();
            }
        }
        tree.roll_up();
        let limits = Limits {
            basis: Basis::Logical,
            depth: 64,
            children: 60,
            min_share: 0.0,
            algorithm: Algorithm::Squarify,
            board: Some(Board {
                w: 1600.0,
                h: 900.0,
                header: 18.0,
                pad: 3.0,
                min_px: 2.0,
            }),
        };
        let started = std::time::Instant::now();
        let tiles = nested(&tree, NodeId::ROOT, 1.0, limits);
        fn count(tiles: &[Tile]) -> usize {
            tiles.iter().map(|t| 1 + count(&t.children)).sum()
        }
        println!("{} tiles in {:?}", count(&tiles), started.elapsed());
    }
}
