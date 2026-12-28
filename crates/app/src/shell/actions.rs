//! Selection, navigation and menu actions on the shell: the size basis, click and
//! double-click, the right-click menu, and the clipboard and Explorer hand-offs.

use gpui_kit::*;
use std::path::PathBuf;
use timberstat_filesystem::{EntryKind, NodeId};

use super::{ContextMenu, MenuTarget, Shell, rings};
use crate::copy_text::{EntryFacts, metadata_text, relative_below_root};
use crate::explore::{Basis, allocated_of, bytes_of};

impl Shell {
    /// A tree row was clicked: a folder becomes the focus of the graphs, a file is selected.
    pub fn tree_select(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let is_dir = self
            .tree
            .as_deref()
            .and_then(|files| files.node(node))
            .is_some_and(|entry| entry.kind() == EntryKind::Directory);
        if is_dir {
            self.focus_on(node, cx);
        } else {
            self.menu = None;
            self.selected = Some(node);
            cx.notify();
        }
    }

    pub fn set_basis(&mut self, basis: Basis, cx: &mut Context<Self>) {
        if self.basis != basis {
            self.basis = basis;
            self.refresh_extensions(cx);
            cx.notify();
        }
    }

    /// Single click selects; double-click on a folder enters it. Works on the tree the charts draw,
    /// so a live snapshot's folders can be entered while a walk runs.
    pub fn click_node(&mut self, node: NodeId, click_count: usize, cx: &mut Context<Self>) {
        self.menu = None;
        let files = self.chart_tree();
        let is_dir = files
            .as_deref()
            .and_then(|files| files.node(node))
            .is_some_and(|entry| entry.kind() == EntryKind::Directory);
        if click_count >= 2 && is_dir {
            self.focus_on(node, cx);
        } else {
            self.selected = Some(node);
            cx.notify();
        }
    }

    /// The sunburst arc under a window position, if any.
    fn sunburst_node_at(&self, at: Point<Pixels>) -> Option<NodeId> {
        let bounds = self.sunburst_bounds.get()?;
        let files = self.chart_tree()?;
        let levels = self.rings_now();
        let arcs = rings::sunburst_arcs(&files, self.focus, self.basis, levels);
        rings::sunburst_hit(&arcs, bounds, at, levels)
    }

    pub fn sunburst_click(
        &mut self,
        at: Point<Pixels>,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        match self.sunburst_node_at(at) {
            Some(node) => self.click_node(node, click_count, cx),
            None => {
                self.menu = None;
                self.selected = None;
                cx.notify();
            }
        }
    }

    pub fn sunburst_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(node) = self.sunburst_node_at(at) {
            self.open_menu(node, at, cx);
        }
    }

    pub fn open_menu(&mut self, node: NodeId, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = Some(ContextMenu {
            target: MenuTarget::Node(node),
            at,
            popup: None,
        });
        cx.notify();
    }

    /// Opens the Files tree header menu to show or hide columns.
    pub fn open_columns_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = Some(ContextMenu {
            target: MenuTarget::TreeColumns,
            at,
            popup: None,
        });
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Puts the node's full path on the clipboard and closes the menu.
    pub fn copy_path(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if let Some(path) = self.path_of_node(node) {
            cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
        }
        self.menu = None;
        cx.notify();
    }

    /// Puts the node's name (no folder part) on the clipboard and closes the menu.
    pub fn copy_name(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let text = self
            .tree
            .as_deref()
            .and_then(|files| files.name(node))
            .map(|name| name.to_string_lossy().into_owned());
        self.put_text(text, cx);
    }

    /// Puts the path below the scan root on the clipboard and closes the menu.
    pub fn copy_relative_path(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let text = self
            .tree
            .as_deref()
            .and_then(|files| files.path_of(node))
            .and_then(|path| relative_below_root(&path))
            .map(|path| path.display().to_string());
        self.put_text(text, cx);
    }

    /// Puts the metadata block (name, path, type, sizes, dates, read-only) on the
    /// clipboard and closes the menu.
    pub fn copy_metadata(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let text = self.entry_facts(node).map(|facts| metadata_text(&facts));
        self.put_text(text, cx);
    }

    fn entry_facts(&self, node: NodeId) -> Option<EntryFacts> {
        let tree = self.tree.as_deref()?;
        let entry = tree.node(node)?;
        let meta = entry.metadata();
        Some(EntryFacts {
            name: tree
                .name(node)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            full_path: self.path_of_node(node)?.display().to_string(),
            kind: entry.kind(),
            logical_size: bytes_of(tree, node, Basis::Logical),
            physical_size: allocated_of(tree, node),
            modified_unix_secs: meta.modified_unix_secs,
            readonly: meta.readonly,
        })
    }

    fn put_text(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.menu = None;
        cx.notify();
    }

    /// Opens a file with its default application and closes the menu. The launch
    /// error, if any, goes to the log.
    pub fn open_file_node(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if let Some(path) = self.path_of_node(node)
            && let Err(error) = crate::open::open_file(&path)
        {
            tracing::error!(%error, path = %path.display(), "could not open the file");
        }
        self.menu = None;
        cx.notify();
    }

    /// Shows the "Open with" chooser for a file and closes the menu.
    pub fn open_with_node(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if let Some(path) = self.path_of_node(node)
            && let Err(error) = crate::open::open_with(&path)
        {
            tracing::error!(%error, path = %path.display(), "could not open the Open with chooser");
        }
        self.menu = None;
        cx.notify();
    }

    /// Opens Explorer with the node selected, and closes the menu.
    pub fn show_in_explorer(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if let Some(path) = self.path_of_node(node)
            && let Err(error) = crate::open::select_in_folder(&path)
        {
            tracing::error!(%error, path = %path.display(), "could not open Explorer");
        }
        self.menu = None;
        cx.notify();
    }

    /// Keyboard on the treemap: arrows, Enter and Space. Backspace (up) is the global
    /// `go_up` key. Returns false for keys it leaves to others.
    pub fn treemap_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(files) = self.chart_tree() else {
            return false;
        };
        // Same order as the tiles: largest first.
        let mut items: Vec<NodeId> = files.children(self.focus).collect();
        items
            .sort_by_key(|id| std::cmp::Reverse(crate::explore::bytes_of(&files, *id, self.basis)));
        let at = self
            .selected
            .and_then(|selected| items.iter().position(|id| *id == selected));
        match key {
            "right" | "down" | "left" | "up" => {
                if items.is_empty() {
                    return true;
                }
                let forward = matches!(key, "right" | "down");
                let next = match (at, forward) {
                    (None, true) => 0,
                    (None, false) => items.len() - 1,
                    (Some(index), true) => (index + 1).min(items.len() - 1),
                    (Some(index), false) => index.saturating_sub(1),
                };
                self.selected = Some(items[next]);
                cx.notify();
                true
            }
            "enter" => {
                if let Some(selected) = self.selected {
                    self.click_node(selected, 2, cx);
                }
                true
            }
            "space" => {
                if let Some(selected) = self.selected {
                    self.click_node(selected, 1, cx);
                }
                true
            }
            _ => false,
        }
    }

    /// The absolute path of a node in the current tree, if it has one.
    pub fn path_of_node(&self, node: NodeId) -> Option<PathBuf> {
        let relative = self.tree.as_deref()?.path_of(node)?;
        let scan_root = self.scan_root.as_ref()?;
        Some(timberstat_fileops::tree_base(scan_root).join(relative))
    }
}
