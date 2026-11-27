//! Drag-and-drop rules: which drops are refused, and which transfer a drop means.
//!
//! GPUI-independent. The UI asks here before it opens the copy or move dialog, and the
//! dialog then runs the usual plan, preview and collision policy. Nothing in this file
//! touches the disk.

use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use crate::transfer_plan::TransferKind;

/// Why a drop onto a folder is not allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropRefusal {
    /// The scan root has no parent inside the scan, so it cannot be moved or copied.
    SourceIsRoot,
    /// The dragged entry is no longer in the tree (removed since the drag began).
    SourceGone,
    /// The drop target is no longer in the tree.
    DestGone,
    /// Only folders take drops. A file or link cannot be the destination.
    NotAFolder,
    /// The drop target is the dragged entry itself.
    OntoItself,
    /// The drop target lies inside the dragged folder, which would copy it into itself.
    IntoItself,
    /// The drop target is the folder the entry already lives in.
    SameFolder,
}

impl DropRefusal {
    /// One sentence for the dialog that reports the refusal.
    pub fn message(self) -> &'static str {
        match self {
            Self::SourceIsRoot => "The top folder of a scan cannot be moved or copied.",
            Self::SourceGone => "The dragged item is no longer in the scan.",
            Self::DestGone => "The folder you dropped on is no longer in the scan.",
            Self::NotAFolder => "Drop onto a folder. Files cannot take dropped items.",
            Self::OntoItself => "An item cannot be dropped onto itself.",
            Self::IntoItself => "A folder cannot be dropped into one of its own subfolders.",
            Self::SameFolder => "The item is already in that folder.",
        }
    }
}

/// Checks a drop of `source` onto `dest` against the in-memory tree.
///
/// The path-level check in [`crate::plan_transfer`] still runs afterwards, against the disk.
/// This check is the cheap, node-level part, so a refused drop never reaches the worker.
pub fn check_drop(tree: &FileTree, source: NodeId, dest: NodeId) -> Result<(), DropRefusal> {
    if source == NodeId::ROOT {
        return Err(DropRefusal::SourceIsRoot);
    }
    let source_node = match tree.node(source) {
        Some(node) if tree.is_attached(source) => node,
        _ => return Err(DropRefusal::SourceGone),
    };
    let dest_node = match tree.node(dest) {
        Some(node) if tree.is_attached(dest) => node,
        _ => return Err(DropRefusal::DestGone),
    };
    if dest_node.kind() != EntryKind::Directory {
        return Err(DropRefusal::NotAFolder);
    }
    if source == dest {
        return Err(DropRefusal::OntoItself);
    }
    let mut ancestor = Some(dest);
    while let Some(id) = ancestor {
        if id == source {
            return Err(DropRefusal::IntoItself);
        }
        ancestor = tree.node(id).and_then(|node| node.parent());
    }
    if source_node.parent() == Some(dest) {
        return Err(DropRefusal::SameFolder);
    }
    Ok(())
}

/// The transfer a drop means. Matches Explorer on one volume: a plain drop moves, and
/// holding Ctrl copies. A move is still confirmed in the preview before anything changes.
pub fn drop_kind(copy_modifier: bool) -> TransferKind {
    if copy_modifier {
        TransferKind::Copy
    } else {
        TransferKind::Move
    }
}
