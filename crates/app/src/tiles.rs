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
/// tile sits in. `share` is the tile's fraction of the whole focused folder.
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
}

/// Lays out the children of `focus` as nested tiles inside a box `aspect` wide and 1 high.
pub fn nested(files: &FileTree, focus: NodeId, aspect: f64, limits: Limits) -> Vec<Tile> {
    place(files, focus, aspect, limits, limits.depth, 1.0)
}

fn place(
    files: &FileTree,
    parent: NodeId,
    aspect: f64,
    limits: Limits,
    depth_left: u32,
    parent_share: f64,
) -> Vec<Tile> {
    let all: Vec<Child> = explore::children(files, parent, limits.basis)
        .into_iter()
        .filter(|child| child.bytes > 0)
        .collect();
    if all.is_empty() || aspect <= 0.0 {
        return Vec::new();
    }
    // Largest first: keep children while they are big enough, fold the tail into one tile.
    let total: f64 = all.iter().map(|child| child.bytes as f64).sum();
    let keep = all
        .iter()
        .enumerate()
        .take_while(|(index, child)| {
            *index < limits.children
                && parent_share * child.bytes as f64 / total >= limits.min_share
        })
        .count()
        .max(1);
    // Folding one item would only rename it.
    let keep = if all.len() - keep == 1 {
        all.len()
    } else {
        keep
    };
    let folded: Vec<Child> = all[keep..].to_vec();
    let kids: Vec<Child> = all[..keep].to_vec();
    let mut values: Vec<f64> = kids.iter().map(|child| child.bytes as f64).collect();
    let folded_bytes: u64 = folded.iter().map(|child| child.bytes).sum();
    if !folded.is_empty() {
        values.push(folded_bytes as f64);
    }
    // Nesting level of this box: 0 for the focused folder's children.
    let level = limits.depth - depth_left;
    let boxes = partition::lay_out(
        limits.algorithm,
        &values,
        Rect {
            x: 0.0,
            y: 0.0,
            w: aspect,
            h: 1.0,
        },
        level,
    );

    let mut out = Vec::new();
    let mut boxes = boxes.into_iter();
    for (child, placed) in kids.into_iter().zip(boxes.by_ref()) {
        // Squarify works in a box `aspect` wide; bring the tile back into the unit square.
        let rect = Rect {
            x: placed.x / aspect,
            y: placed.y,
            w: placed.w / aspect,
            h: placed.h,
        };
        let share = parent_share * rect.area();
        if rect.area() <= 0.0 {
            continue;
        }
        let children = if child.is_dir && depth_left > 1 {
            // The tile's physical shape: its unit width times the box aspect, over its height.
            let child_aspect = rect.w * aspect / rect.h;
            place(
                files,
                child.node,
                child_aspect,
                limits,
                depth_left - 1,
                share,
            )
        } else {
            Vec::new()
        };
        let mut tile = Tile {
            node: child.node,
            name: child.name,
            bytes: child.bytes,
            is_dir: child.is_dir,
            rect,
            share,
            children,
            more: 0,
        };
        collapse_chain(&mut tile);
        out.push(tile);
    }
    if let Some(placed) = boxes.next().filter(|_| !folded.is_empty()) {
        let rect = Rect {
            x: placed.x / aspect,
            y: placed.y,
            w: placed.w / aspect,
            h: placed.h,
        };
        if rect.area() > 0.0 {
            out.push(Tile {
                node: parent,
                name: format!("{} more items", folded.len()),
                bytes: folded_bytes,
                is_dir: false,
                rect,
                share: parent_share * rect.area(),
                children: Vec::new(),
                more: folded.len() as u32,
            });
        }
    }
    out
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
}
