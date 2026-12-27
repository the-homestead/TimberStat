//! Live charts during a walk. The walk hands over snapshots of its partly built tree; this module
//! turns each one into a small tree the charts can draw (with the free-space and not-yet-scanned
//! slices of a drive), keeps the focused folder pointing at the same place across snapshots, and
//! holds the tweens that move shapes from one snapshot's geometry to the next.

use std::{
    cell::RefCell,
    ffi::OsString,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use timberstat_core::{
    free_space::DriveSplit,
    tween::{Geometry, Tweens},
};
use timberstat_filesystem::{EntryKind, FileTree, Metadata, NewEntry, NodeId, Totals};

use crate::{explore::Slice, layout};

/// Name of the slice for drive space that is free when the scan starts. Fixed in size.
pub const FREE_NAME: &str = "Free space";
/// Name of the slice for used space the walk has not counted yet. It shrinks as the walk runs.
pub const UNSCANNED_NAME: &str = "Not scanned yet";
/// Folder levels a snapshot expands below its root. Matches what the treemap draws.
const SNAPSHOT_DEPTH: u32 = 3;
/// Children a snapshot keeps per folder, largest first. The rest fold into their parent.
const SNAPSHOT_CHILDREN: usize = 40;
/// Frame gap while a tween runs (about 60 Hz).
pub const TWEEN_FRAME: Duration = Duration::from_millis(16);

/// Where the walk leaves its newest snapshot for the window to pick up.
pub type SnapshotSlot = Arc<Mutex<Option<FileTree>>>;

/// One tween set per chart. Keys are item paths, so a shape keeps its identity across snapshots.
#[derive(Default)]
pub struct ChartTweens {
    pub treemap: Tweens<String>,
    pub sunburst: Tweens<String>,
    pub pie: Tweens<String>,
}

impl ChartTweens {
    /// True while any chart is still moving at `now`.
    pub fn active(&self, now: Instant) -> bool {
        self.treemap.active(now) || self.sunburst.active(now) || self.pie.active(now)
    }

    /// Drops every track, for when the walk ends and the finished tree replaces the snapshots.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Access to the live tweens for one frame: the shared cell and the time the frame is drawn at.
#[derive(Clone, Copy)]
pub struct LiveTween<'a> {
    pub tweens: &'a RefCell<ChartTweens>,
    pub now: Instant,
}

/// A stable key for a node: its path from the root. Node ids change between snapshots, paths do not.
pub fn key_of(files: &FileTree, node: NodeId) -> String {
    files
        .path_of(node)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// True for the free-space and not-yet-scanned slices, which are drawn gray.
pub fn is_synthetic(name: &str) -> bool {
    name == FREE_NAME || name == UNSCANNED_NAME
}

/// Builds the tree the charts draw from a rolled-up walk snapshot. Folders past the depth limit
/// become leaves with their full totals. Each folder keeps its largest children; the rest fold
/// into the folder's own size, so every total stays exact. With a drive split, a free slice and a
/// not-yet-scanned slice sit at the root, so the charts total the drive's capacity.
pub fn prune(src: &FileTree, split: Option<DriveSplit>) -> FileTree {
    let root = src.root();
    let kept = top_children(src, root);
    let root_name = src
        .name(root)
        .map_or_else(Default::default, |name| name.to_os_string());
    let mut out = FileTree::with_root(NewEntry {
        name: root_name,
        kind: EntryKind::Directory,
        logical_size: remainder(src, root, &kept).logical,
        physical_size: None,
        identity: None,
        hardlink_duplicate: false,
        unreadable: false,
        metadata: Metadata::default(),
    });
    for child in kept {
        add_kid(src, &mut out, NodeId::ROOT, child, 1);
    }
    if let Some(split) = split {
        let scanned = src.node(root).map_or(0, |node| node.totals().logical);
        add_slice(&mut out, FREE_NAME, split.free);
        add_slice(&mut out, UNSCANNED_NAME, split.unscanned(scanned));
    }
    out.roll_up();
    out
}

/// The largest children of a folder, at most [`SNAPSHOT_CHILDREN`] of them, largest first.
/// Selects before sorting, so a folder with many children is not fully sorted on every snapshot.
fn top_children(src: &FileTree, folder: NodeId) -> Vec<NodeId> {
    let size = |id: &NodeId| src.node(*id).map_or(0, |n| n.totals().logical);
    let mut kids: Vec<NodeId> = src.children(folder).collect();
    if kids.len() > SNAPSHOT_CHILDREN {
        kids.select_nth_unstable_by_key(SNAPSHOT_CHILDREN, |id| std::cmp::Reverse(size(id)));
        kids.truncate(SNAPSHOT_CHILDREN);
    }
    kids.sort_by_key(|id| std::cmp::Reverse(size(id)));
    kids
}

/// What a folder holds apart from the kept children: its own size, once they are removed.
fn remainder(src: &FileTree, folder: NodeId, kept: &[NodeId]) -> Totals {
    let mut own = src
        .node(folder)
        .map_or_else(Totals::default, |node| node.totals());
    for id in kept {
        if let Some(child) = src.node(*id) {
            let t = child.totals();
            own.logical = own.logical.saturating_sub(t.logical);
            own.physical = own.physical.saturating_sub(t.physical);
        }
    }
    own
}

/// Adds `kid` (a child of `src`) under `to` (in `out`). Folders within the depth limit keep
/// their own remainder and their largest children; everything else is a leaf with full totals.
fn add_kid(src: &FileTree, out: &mut FileTree, to: NodeId, kid: NodeId, depth: u32) {
    let Some(node) = src.node(kid) else {
        return;
    };
    let totals = node.totals();
    let expand = node.kind() == EntryKind::Directory && depth < SNAPSHOT_DEPTH;
    let (size, kept) = if expand {
        let kept = top_children(src, kid);
        (remainder(src, kid, &kept), kept)
    } else {
        (totals, Vec::new())
    };
    let Ok(new_id) = out.add_child(
        to,
        NewEntry {
            name: src.name(kid).unwrap_or_default().to_os_string(),
            kind: node.kind(),
            logical_size: size.logical,
            physical_size: totals.physical_known.then_some(size.physical),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: node.metadata().clone(),
        },
    ) else {
        return;
    };
    for child in kept {
        add_kid(src, out, new_id, child, depth + 1);
    }
}

/// Adds a synthetic leaf slice under the root. Zero-sized slices are skipped.
fn add_slice(out: &mut FileTree, name: &str, bytes: u64) {
    if bytes == 0 {
        return;
    }
    let _ = out.add_child(
        NodeId::ROOT,
        NewEntry {
            name: name.into(),
            kind: EntryKind::Other,
            logical_size: bytes,
            physical_size: Some(bytes),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
        },
    );
}

/// The node in `new` that is the same folder as `node` in `old`, found by its path of names
/// from the root. `None` when `old` is unknown or the folder is not in `new` yet.
pub fn find_by_path(old: Option<&FileTree>, node: NodeId, new: &FileTree) -> Option<NodeId> {
    let old = old?;
    let mut names: Vec<OsString> = Vec::new();
    let mut current = node;
    while current != NodeId::ROOT {
        let entry = old.node(current)?;
        names.push(old.name(current).unwrap_or_default().to_os_string());
        current = entry.parent()?;
    }
    let mut at = NodeId::ROOT;
    for name in names.iter().rev() {
        at = new.children(at).find(|child| {
            new.name(*child)
                .is_some_and(|child_name| child_name == name.as_os_str())
        })?;
    }
    Some(at)
}

/// Where the focus should point in `new`. Falls back to the root when that folder is not in
/// the snapshot yet.
pub fn remap_focus(old: Option<&FileTree>, focus: NodeId, new: &FileTree) -> NodeId {
    find_by_path(old, focus, new).unwrap_or(NodeId::ROOT)
}

/// True when the node is one of the synthetic drive slices (free or not yet scanned).
pub fn is_synthetic_node(files: &FileTree, node: NodeId) -> bool {
    files
        .node(node)
        .and_then(|_| files.name(node))
        .is_some_and(|name| is_synthetic(&name.to_string_lossy()))
}

/// The shown value of each pie slice this frame, tweened from its last value.
pub fn pie_values(files: &FileTree, slices: &[Slice], live: LiveTween<'_>) -> Vec<f64> {
    let mut tweens = live.tweens.borrow_mut();
    tweens.pie.begin_frame();
    let values = slices
        .iter()
        .map(|slice| {
            let key = match slice.node {
                Some(node) => key_of(files, node),
                None => "\u{0}other".to_string(),
            };
            let target: Geometry = [slice.bytes as f64, 0.0, 0.0, 0.0];
            tweens.pie.target(&key, target, live.now)[0]
        })
        .collect();
    tweens.pie.end_frame();
    values
}

/// The shown start and end of each sunburst arc this frame, tweened from their last span.
pub fn sunburst_spans(
    files: &FileTree,
    arcs: &[layout::Arc<NodeId>],
    live: LiveTween<'_>,
) -> Vec<(f64, f64)> {
    let mut tweens = live.tweens.borrow_mut();
    tweens.sunburst.begin_frame();
    let spans = arcs
        .iter()
        .map(|arc| {
            let key = key_of(files, arc.item);
            let g = tweens
                .sunburst
                .target(&key, [arc.start, arc.end, 0.0, 0.0], live.now);
            (g[0], g[1])
        })
        .collect();
    tweens.sunburst.end_frame();
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(tree: &mut FileTree, parent: NodeId, name: &str, bytes: u64) -> NodeId {
        tree.add_child(
            parent,
            NewEntry {
                name: name.into(),
                kind: EntryKind::File,
                logical_size: bytes,
                physical_size: Some(bytes),
                identity: None,
                hardlink_duplicate: false,
                unreadable: false,
                metadata: Metadata::default(),
            },
        )
        .expect("child")
    }

    fn folder(tree: &mut FileTree, parent: NodeId, name: &str) -> NodeId {
        tree.add_child(
            parent,
            NewEntry::directory(name.into(), Metadata::default()),
        )
        .expect("folder")
    }

    fn sample() -> FileTree {
        let mut tree = FileTree::with_root(NewEntry::directory("D:".into(), Metadata::default()));
        let docs = folder(&mut tree, NodeId::ROOT, "docs");
        file(&mut tree, docs, "a.txt", 300);
        file(&mut tree, NodeId::ROOT, "big.iso", 500);
        tree.roll_up();
        tree
    }

    #[test]
    fn prune_keeps_totals_exact() {
        let out = prune(&sample(), None);
        assert_eq!(out.node(out.root()).expect("root").totals().logical, 800);
    }

    #[test]
    fn prune_keeps_a_folder_total_when_children_are_dropped() {
        let mut src = FileTree::with_root(NewEntry::directory("D:".into(), Metadata::default()));
        let dir = folder(&mut src, NodeId::ROOT, "many");
        for index in 0..(SNAPSHOT_CHILDREN + 5) {
            file(&mut src, dir, &format!("f{index}"), 10);
        }
        src.roll_up();
        let out = prune(&src, None);
        let dir_out = out.children(out.root()).next().expect("folder kept");
        let total = out.node(dir_out).expect("node").totals().logical;
        assert_eq!(
            total,
            10 * (SNAPSHOT_CHILDREN as u64 + 5),
            "dropped files still count"
        );
    }

    #[test]
    fn drive_split_adds_fixed_free_and_shrinking_unscanned() {
        let split = DriveSplit::new(2_000, 1_000);
        let out = prune(&sample(), Some(split));
        assert_eq!(
            out.node(out.root()).expect("root").totals().logical,
            2_000,
            "scanned plus free plus unscanned is the capacity"
        );
        let names: Vec<String> = out
            .children(out.root())
            .map(|id| {
                out.name(id)
                    .unwrap_or(std::ffi::OsStr::new(""))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(names.iter().any(|name| name == FREE_NAME));
        assert!(names.iter().any(|name| name == UNSCANNED_NAME));
    }

    #[test]
    fn remap_focus_follows_the_folder_by_name() {
        let old = sample();
        let docs = old.children(old.root()).next().expect("docs");
        let new = prune(&sample(), None);
        let mapped = remap_focus(Some(&old), docs, &new);
        assert_eq!(new.name(mapped).unwrap(), "docs");
        assert_eq!(remap_focus(None, docs, &new), NodeId::ROOT);
    }

    #[test]
    fn remap_focus_falls_back_to_root_when_folder_is_gone() {
        let old = sample();
        let docs = old.children(old.root()).next().expect("docs");
        let mut bare = FileTree::with_root(NewEntry::directory("D:".into(), Metadata::default()));
        bare.roll_up();
        assert_eq!(remap_focus(Some(&old), docs, &bare), NodeId::ROOT);
    }
}
