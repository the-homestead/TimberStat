//! File-manager navigation: several marked items at once, back and forward through the
//! folders opened, bookmarks and recently scanned folders, and dragging items onto a folder.
//!
//! Marking never changes the disk. Delete, copy and move act on every marked item when the
//! item they are started from is one of them; otherwise on that item alone.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use gpui_kit::*;
use timberstat_core::config;
use timberstat_filesystem::{EntryKind, NodeId};

use super::Shell;

/// Folders kept in each direction of the back/forward history.
const NAV_DEPTH: usize = 100;
/// Recent scan locations kept in config.json.
pub(super) const RECENT_MAX: usize = 15;

#[derive(Default)]
pub struct NavigationUi {
    /// Items marked for a multi-item action (Ctrl+click).
    pub(super) marked: BTreeSet<NodeId>,
    back: Vec<NodeId>,
    forward: Vec<NodeId>,
    pub(super) bookmarks: Vec<PathBuf>,
    pub(super) recent: Vec<PathBuf>,
    pub(super) places_open: bool,
}

impl NavigationUi {
    pub(super) fn new(bookmarks: Vec<PathBuf>, recent: Vec<PathBuf>) -> Self {
        Self {
            bookmarks,
            recent,
            ..Self::default()
        }
    }

    pub(super) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(super) fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// A new tree: node ids from the old one mean nothing now.
    pub(super) fn reset_for_tree(&mut self) {
        self.marked.clear();
        self.back.clear();
        self.forward.clear();
    }
}

/// Items dragged from the Files tree. Dropped on a folder, they open Move (or Copy with Ctrl).
#[derive(Clone, Debug)]
pub struct DraggedItems {
    pub nodes: Vec<NodeId>,
    pub label: String,
}

/// The small card that follows the pointer while items are dragged.
pub struct DragCard(pub String);

impl Render for DragCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::widgets::Palette::from_app(cx);
        div()
            .px_2()
            .py_1()
            .rounded(p.radius)
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_sm()
            .child(self.0.clone())
    }
}

impl Shell {
    /// Records a folder change for Back. Called by `focus_on` before the focus moves.
    pub(super) fn record_navigation(&mut self, from: NodeId, to: NodeId) {
        if from == to {
            return;
        }
        self.nav.back.push(from);
        if self.nav.back.len() > NAV_DEPTH {
            self.nav.back.remove(0);
        }
        self.nav.forward.clear();
    }

    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.step_history(true, cx);
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.step_history(false, cx);
    }

    fn step_history(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        loop {
            let next = if back {
                self.nav.back.pop()
            } else {
                self.nav.forward.pop()
            };
            let Some(next) = next else {
                return;
            };
            // A folder removed since (delete, move) is skipped, not shown as an error.
            if tree.node(next).is_none() {
                continue;
            }
            let current = self.focus;
            if back {
                self.nav.forward.push(current);
            } else {
                self.nav.back.push(current);
            }
            self.focus_without_history(next, cx);
            return;
        }
    }

    /// The item keys act on: the selection, or the folder on show.
    fn key_target(&self) -> NodeId {
        self.selected.unwrap_or(self.focus)
    }

    /// Wheel up on the treemap: opens the folder under the pointer that sits directly inside
    /// the one on show (a file opens nothing).
    pub(super) fn zoom_into(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.chart_tree() else {
            return;
        };
        let mut at = node;
        while let Some(parent) = tree.node(at).and_then(|entry| entry.parent()) {
            if parent == self.focus {
                if tree.node(at).map(|entry| entry.kind()) == Some(EntryKind::Directory) {
                    self.focus_on(at, cx);
                }
                return;
            }
            at = parent;
        }
    }

    /// Backspace: the folder above the one on show.
    pub(super) fn go_up(&mut self, cx: &mut Context<Self>) {
        let parent = self
            .tree
            .as_deref()
            .and_then(|tree| tree.node(self.focus))
            .and_then(|entry| entry.parent());
        if let Some(parent) = parent {
            let from = self.focus;
            self.focus_on(parent, cx);
            self.selected = Some(from);
        }
    }

    /// `x`: marks or unmarks the selected item.
    pub(super) fn mark_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.selected {
            if self.nav.marked.contains(&selected) {
                self.nav.marked.remove(&selected);
            } else {
                self.nav.marked.insert(selected);
            }
            cx.notify();
        }
    }

    /// Delete: the Recycle Bin dialog for the selection (all marked items when it is marked).
    /// The dialog previews and asks; nothing is deleted by the key itself.
    pub(super) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let target = self.key_target();
        if target != NodeId::ROOT && !self.scan_io.imported {
            self.begin_delete(target, timberstat_fileops::DeleteMode::RecycleBin, cx);
        }
    }

    pub(super) fn properties_selected(&mut self, cx: &mut Context<Self>) {
        if !self.scan_io.imported {
            let target = self.key_target();
            self.open_properties(target, cx);
        }
    }

    pub(super) fn reveal_selected(&mut self, cx: &mut Context<Self>) {
        if !self.scan_io.imported {
            let target = self.key_target();
            self.show_in_explorer(target, cx);
        }
    }

    /// `d`: size or size on disk.
    pub(super) fn toggle_basis(&mut self, cx: &mut Context<Self>) {
        let next = match self.basis {
            crate::explore::Basis::Logical => crate::explore::Basis::Allocated,
            crate::explore::Basis::Allocated => crate::explore::Basis::Logical,
        };
        self.set_basis(next, cx);
    }

    /// Ctrl+click: adds or removes one item from the marked set.
    pub(super) fn toggle_mark(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if node == NodeId::ROOT {
            return;
        }
        if !self.nav.marked.remove(&node) {
            // The single selection joins the set, so Ctrl+click extends it.
            if let Some(selected) = self.selected.filter(|s| *s != NodeId::ROOT) {
                self.nav.marked.insert(selected);
            }
            self.nav.marked.insert(node);
        }
        self.selected = Some(node);
        self.menu = None;
        cx.notify();
    }

    /// Marks every item directly inside the folder on show.
    pub(super) fn mark_all_here(&mut self, cx: &mut Context<Self>) {
        if let Some(tree) = self.tree.as_deref() {
            self.nav.marked = tree.children(self.focus).collect();
        }
        self.menu = None;
        cx.notify();
    }

    /// Marks what is unmarked inside the folder on show, and unmarks the rest.
    pub(super) fn invert_marks_here(&mut self, cx: &mut Context<Self>) {
        if let Some(tree) = self.tree.as_deref() {
            let here: BTreeSet<NodeId> = tree.children(self.focus).collect();
            let outside: BTreeSet<NodeId> = self
                .nav
                .marked
                .iter()
                .copied()
                .filter(|n| !here.contains(n))
                .collect();
            let flipped = here.into_iter().filter(|n| !self.nav.marked.contains(n));
            self.nav.marked = outside.into_iter().chain(flipped).collect();
        }
        self.menu = None;
        cx.notify();
    }

    pub(super) fn clear_marks(&mut self, cx: &mut Context<Self>) {
        self.nav.marked.clear();
        self.menu = None;
        cx.notify();
    }

    /// What an action started on `node` acts on: every marked item when `node` is marked,
    /// otherwise `node` alone.
    pub(super) fn targets_for(&self, node: NodeId) -> Vec<NodeId> {
        if self.nav.marked.len() > 1 && self.nav.marked.contains(&node) {
            self.nav.marked.iter().copied().collect()
        } else {
            vec![node]
        }
    }

    /// Items dropped on a folder row: opens Move (Copy with Ctrl) with that folder filled in.
    /// Nothing moves until the user reviews the preview and confirms.
    pub(super) fn drop_on_folder(
        &mut self,
        items: &DraggedItems,
        folder: NodeId,
        copy: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = self.tree.as_deref() else {
            return;
        };
        if tree.node(folder).map(|e| e.kind()) != Some(EntryKind::Directory) {
            return;
        }
        // A folder cannot go into itself or below itself; dropping on its own parent is a no-op.
        let mut items_ok: Vec<NodeId> = Vec::new();
        for node in &items.nodes {
            let mut above = Some(folder);
            let mut inside_self = false;
            while let Some(step) = above {
                if step == *node {
                    inside_self = true;
                    break;
                }
                above = tree.node(step).and_then(|e| e.parent());
            }
            let same_parent = tree.node(*node).and_then(|e| e.parent()) == Some(folder);
            if !inside_self && !same_parent {
                items_ok.push(*node);
            }
        }
        let Some((&first, rest)) = items_ok.split_first() else {
            return;
        };
        let Some(dest) = self.path_of_node(folder) else {
            return;
        };
        let kind = if copy {
            super::fileops_ui::TransferKindUi::Copy
        } else {
            super::fileops_ui::TransferKindUi::Move
        };
        self.begin_transfer_many(first, rest.to_vec(), kind, Some(dest), cx);
    }

    /// Context menu on a folder: remembers it under Places.
    pub(super) fn bookmark_node(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(path) = self.path_of_node(node)
            && !self.nav.bookmarks.contains(&path)
        {
            self.nav.bookmarks.push(path);
            self.store_places();
        }
        cx.notify();
    }

    pub(super) fn remove_bookmark(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.nav.bookmarks.len() {
            self.nav.bookmarks.remove(index);
            self.store_places();
            cx.notify();
        }
    }

    /// Notes a folder that was just scanned at the front of Recent.
    pub(super) fn remember_location(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.nav.recent.retain(|old| *old != path);
        self.nav.recent.insert(0, path);
        self.nav.recent.truncate(RECENT_MAX);
        self.store_places();
    }

    pub(super) fn toggle_places(&mut self, cx: &mut Context<Self>) {
        self.nav.places_open = !self.nav.places_open;
        cx.notify();
    }

    /// Scans a bookmarked or recent folder. A folder that no longer exists says so.
    pub(super) fn open_place(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.nav.places_open = false;
        if !path.is_dir() {
            self.view_note = Some(format!(
                "{} is not a folder on this computer now.",
                path.display()
            ));
            cx.notify();
            return;
        }
        self.start_walk(path, cx);
    }

    fn store_places(&self) {
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) =
                    config::store_places(&path, self.nav.bookmarks.clone(), self.nav.recent.clone())
                {
                    tracing::error!(%error, "places changed but could not be saved");
                }
            }
            Err(error) => tracing::error!(%error, "places changed but no config path is available"),
        }
    }
}

/// The Places dialog: bookmarks and recently scanned folders. A click scans that folder.
pub(super) fn places_overlay(
    shell: &Shell,
    p: super::widgets::Palette,
    handle: Entity<Shell>,
) -> Option<Div> {
    use gpui_kit::component::{
        button::{Button, ButtonVariants},
        tag::Tag,
        *,
    };
    if !shell.nav.places_open {
        return None;
    }
    let busy = shell.is_busy();
    let row = |id: (&'static str, usize), path: &PathBuf, handle: Entity<Shell>| {
        let target = path.clone();
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded(p.radius_sm)
            .text_sm()
            .truncate()
            .cursor_pointer()
            .hover(|style| style.bg(p.background))
            .child(path.display().to_string())
            .on_click(move |_, _, cx| {
                let target = target.clone();
                handle.update(cx, |shell, cx| shell.open_place(target, cx))
            })
    };
    let mut body = div().v_flex().gap_2();
    if busy {
        body = body.child(
            div()
                .text_sm()
                .text_color(p.warning)
                .child("A scan or file operation is running. Places open once it ends."),
        );
    }
    body = body.child(div().font_weight(FontWeight::SEMIBOLD).child("Bookmarks"));
    if shell.nav.bookmarks.is_empty() {
        body = body.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("Right-click a folder and choose Bookmark folder."),
        );
    }
    for (index, path) in shell.nav.bookmarks.iter().enumerate() {
        let remove = handle.clone();
        body = body.child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .child(div().flex_1().min_w_0().child(row(
                    ("place-bookmark", index),
                    path,
                    handle.clone(),
                )))
                .child(
                    Button::new(("place-bookmark-remove", index))
                        .xsmall()
                        .ghost()
                        .label("Remove")
                        .on_click(move |_, _, cx| {
                            remove.update(cx, |shell, cx| shell.remove_bookmark(index, cx))
                        }),
                ),
        );
    }
    body = body.child(
        div()
            .pt_2()
            .font_weight(FontWeight::SEMIBOLD)
            .child("Recent"),
    );
    if shell.nav.recent.is_empty() {
        body = body.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("No folders scanned yet."),
        );
    }
    for (index, path) in shell.nav.recent.iter().enumerate() {
        body = body.child(row(("place-recent", index), path, handle.clone()));
    }
    let close = handle;
    body = body.child(
        div().h_flex().justify_end().child(
            Button::new("places-close")
                .outline()
                .label("Close")
                .on_click(move |_, _, cx| close.update(cx, |shell, cx| shell.toggle_places(cx))),
        ),
    );
    Some(super::fileops_ui::dialog_frame(
        "Places",
        Tag::secondary().child("Ctrl+B"),
        body,
        p,
    ))
}
