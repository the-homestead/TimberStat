//! Context-menu file operations that change the disk and then the in-memory tree:
//! new folder, new file, duplicate, and cut / paste. Cut and paste reuse the copy
//! and move dialog, so the destination is previewed and confirmed before anything moves.

use std::sync::Arc;

use gpui_kit::*;
use timberstat_fileops::{
    apply_create, apply_duplicate, create_file, create_folder, duplicate_path, first_free_name,
};
use timberstat_filesystem::{EntryKind, NodeId};

use super::TransferKindUi;
use crate::shell::Shell;

/// The node a Cut picked up, waiting for a Paste. Stays set until a paste finds it
/// gone (moved away or deleted), so a cancelled paste keeps it.
#[derive(Debug, Default)]
pub struct ClipboardUi {
    cut: Option<NodeId>,
}

impl Shell {
    fn kind_of(&self, node: NodeId) -> Option<EntryKind> {
        self.tree
            .as_deref()
            .and_then(|files| files.node(node))
            .map(|entry| entry.kind())
    }

    /// Creates a new empty folder or file inside `folder` under a free default name,
    /// then selects it so the user can rename it with the Rename action.
    pub(in crate::shell) fn new_entry(
        &mut self,
        folder: NodeId,
        is_dir: bool,
        cx: &mut Context<Shell>,
    ) {
        self.menu = None;
        if self.is_busy() || self.kind_of(folder) != Some(EntryKind::Directory) {
            cx.notify();
            return;
        }
        let Some(parent) = self.path_of_node(folder) else {
            cx.notify();
            return;
        };
        let base = if is_dir { "New folder" } else { "New file.txt" };
        let Some(name) = first_free_name(&parent, base, is_dir) else {
            tracing::error!(folder = %parent.display(), "no free name for a new entry");
            cx.notify();
            return;
        };
        let made = if is_dir {
            create_folder(&parent, &name).map(|_| ())
        } else {
            create_file(&parent, &name).map(|_| ())
        };
        match made {
            Ok(()) => {
                if let Some(files) = self.tree.as_mut() {
                    match apply_create(Arc::make_mut(files), folder, &name, is_dir) {
                        Some(id) => self.selected = Some(id),
                        None => tracing::error!(
                            folder = %parent.display(),
                            "created on disk but the folder is not in the tree"
                        ),
                    }
                }
                self.refresh_after_tree_edit(cx);
            }
            Err(failure) => tracing::error!(
                path = %failure.path.display(),
                reason = failure.reason.label(),
                detail = %failure.detail,
                "could not create the entry"
            ),
        }
        cx.notify();
    }

    /// Copies `node` beside itself under a free name and adds the copy to the tree.
    pub(in crate::shell) fn duplicate_node(&mut self, node: NodeId, cx: &mut Context<Shell>) {
        self.menu = None;
        if self.is_busy() || node == NodeId::ROOT || self.kind_of(node).is_none() {
            cx.notify();
            return;
        }
        let Some(source) = self.path_of_node(node) else {
            cx.notify();
            return;
        };
        match duplicate_path(&source) {
            Ok(copy) => {
                if let (Some(name), Some(files)) = (copy.file_name(), self.tree.as_mut()) {
                    match apply_duplicate(Arc::make_mut(files), node, name) {
                        Some(id) => self.selected = Some(id),
                        None => tracing::error!(
                            path = %copy.display(),
                            "duplicated on disk but the original is not in the tree"
                        ),
                    }
                }
                self.refresh_after_tree_edit(cx);
            }
            Err(failures) => {
                for failure in failures {
                    tracing::error!(
                        path = %failure.path.display(),
                        reason = failure.reason.label(),
                        detail = %failure.detail,
                        "could not duplicate"
                    );
                }
            }
        }
        cx.notify();
    }

    /// Marks `node` for a later Paste. Nothing moves yet.
    pub(in crate::shell) fn cut_node(&mut self, node: NodeId, cx: &mut Context<Shell>) {
        self.menu = None;
        if node != NodeId::ROOT && self.kind_of(node).is_some() {
            self.clipboard.cut = Some(node);
        }
        cx.notify();
    }

    /// Opens the move dialog for the cut node with `folder` as the destination. The
    /// user still reviews the preview and confirms; a paste never moves on its own.
    pub(in crate::shell) fn paste_into(&mut self, folder: NodeId, cx: &mut Context<Shell>) {
        self.menu = None;
        let Some(cut) = self.clipboard.cut else {
            cx.notify();
            return;
        };
        let still_there = self
            .tree
            .as_deref()
            .is_some_and(|files| files.is_attached(cut));
        if !still_there {
            // Moved or deleted since the Cut: nothing to paste, so drop the clipboard.
            self.clipboard.cut = None;
            cx.notify();
            return;
        }
        if self.kind_of(folder) != Some(EntryKind::Directory) {
            cx.notify();
            return;
        }
        let Some(dest) = self.path_of_node(folder) else {
            cx.notify();
            return;
        };
        self.begin_transfer(cut, TransferKindUi::Move, cx);
        if self.transfer.stage == super::transfer::TransferStage::Editing {
            self.transfer.dest_text = dest.display().to_string();
        }
    }

    /// The pending Cut's name, for the menu label. `None` when nothing is cut.
    pub(in crate::shell) fn cut_name(&self) -> Option<String> {
        let node = self.clipboard.cut?;
        self.tree
            .as_deref()
            .and_then(|files| files.node(node))
            .map(|entry| entry.name().to_string_lossy().into_owned())
    }
}
