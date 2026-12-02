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

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use timberstat_filesystem::{Metadata, NewEntry};

    use super::*;

    struct Fixture {
        tree: FileTree,
        docs: NodeId,
        inner: NodeId,
        music: NodeId,
        file: NodeId,
    }

    /// root/{docs/{inner/, a.txt}, music/}
    fn fixture() -> Fixture {
        let dir = |name: &str| NewEntry::directory(OsString::from(name), Metadata::default());
        let mut tree = FileTree::with_root(dir("root"));
        let docs = tree.add_child(NodeId::ROOT, dir("docs")).unwrap();
        let inner = tree.add_child(docs, dir("inner")).unwrap();
        let music = tree.add_child(NodeId::ROOT, dir("music")).unwrap();
        let mut file = NewEntry::directory(OsString::from("a.txt"), Metadata::default());
        file.kind = EntryKind::File;
        let file = tree.add_child(docs, file).unwrap();
        Fixture {
            tree,
            docs,
            inner,
            music,
            file,
        }
    }

    #[test]
    fn a_folder_can_be_dropped_into_another_folder() {
        let f = fixture();
        assert_eq!(check_drop(&f.tree, f.docs, f.music), Ok(()));
        assert_eq!(check_drop(&f.tree, f.file, f.music), Ok(()));
        assert_eq!(check_drop(&f.tree, f.inner, NodeId::ROOT), Ok(()));
    }

    #[test]
    fn every_refusal_is_reported_by_name() {
        let mut f = fixture();
        assert_eq!(
            check_drop(&f.tree, NodeId::ROOT, f.music),
            Err(DropRefusal::SourceIsRoot)
        );
        assert_eq!(
            check_drop(&f.tree, f.docs, f.file),
            Err(DropRefusal::NotAFolder)
        );
        assert_eq!(
            check_drop(&f.tree, f.music, f.music),
            Err(DropRefusal::OntoItself)
        );
        assert_eq!(
            check_drop(&f.tree, f.docs, f.inner),
            Err(DropRefusal::IntoItself)
        );
        assert_eq!(
            check_drop(&f.tree, f.file, f.docs),
            Err(DropRefusal::SameFolder)
        );

        let music = f.music;
        f.tree.detach(music).unwrap();
        assert_eq!(
            check_drop(&f.tree, music, f.docs),
            Err(DropRefusal::SourceGone)
        );
        assert_eq!(
            check_drop(&f.tree, f.docs, music),
            Err(DropRefusal::DestGone)
        );
        let unknown = NodeId::from_index(10_000).unwrap();
        assert_eq!(
            check_drop(&f.tree, unknown, f.docs),
            Err(DropRefusal::SourceGone)
        );
        assert_eq!(
            check_drop(&f.tree, f.file, unknown),
            Err(DropRefusal::DestGone)
        );
    }

    #[test]
    fn each_refusal_has_its_own_sentence() {
        let all = [
            DropRefusal::SourceIsRoot,
            DropRefusal::SourceGone,
            DropRefusal::DestGone,
            DropRefusal::NotAFolder,
            DropRefusal::OntoItself,
            DropRefusal::IntoItself,
            DropRefusal::SameFolder,
        ];
        let messages: std::collections::HashSet<&str> =
            all.iter().map(|refusal| refusal.message()).collect();
        assert_eq!(messages.len(), all.len());
        assert!(messages.iter().all(|message| message.ends_with('.')));
    }

    #[test]
    fn ctrl_copies_and_a_plain_drop_moves() {
        assert_eq!(drop_kind(true), TransferKind::Copy);
        assert_eq!(drop_kind(false), TransferKind::Move);
    }
}
