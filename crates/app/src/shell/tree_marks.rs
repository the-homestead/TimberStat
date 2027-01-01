//! Multi-select in the Files tree: Ctrl+click toggles one row, Shift+click and Shift+arrows
//! mark the run of visible rows from the anchor, and Escape clears. None of these open or
//! close a folder, so the rows stay where they are.

use gpui_kit::component::tree::TreeState;
use gpui_kit::*;
use timberstat_filesystem::NodeId;

use super::Shell;

impl Shell {
    /// The nodes of the tree's rows, top to bottom. Placeholder rows have none.
    fn tree_rows(&self, cx: &App) -> Vec<Option<NodeId>> {
        let Some(state) = self.tree_state.as_ref() else {
            return Vec::new();
        };
        let tree = state.read(cx);
        (0..)
            .map_while(|ix| tree.entry(ix))
            .map(|entry| node_of(&entry.item().id))
            .collect()
    }

    /// Moves the tree's cursor to `node` without opening or closing anything.
    fn move_tree_cursor(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let Some(ix) = self.tree_rows(cx).iter().position(|row| *row == Some(node)) else {
            return;
        };
        if let Some(state) = self.tree_state.clone() {
            state.update(cx, |tree: &mut TreeState, cx| {
                tree.set_selected_index(Some(ix), cx);
            });
        }
    }

    /// A plain click: the marks go, and the row starts the next range.
    pub(super) fn tree_row_click(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.clear_marks(cx);
        self.nav.anchor = Some(node);
        self.tree_select(node, cx);
    }

    /// Ctrl+click: adds or removes one row. The row clicked before joins an empty set, so
    /// Ctrl+click extends a selection.
    pub(super) fn tree_toggle_mark(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if node == NodeId::ROOT {
            return;
        }
        if !self.nav.marked.remove(&node) {
            if self.nav.marked.is_empty() {
                let rows = self.tree_rows(cx);
                let previous = self
                    .nav
                    .anchor
                    .filter(|anchor| *anchor != NodeId::ROOT && rows.contains(&Some(*anchor)));
                self.nav.marked.extend(previous);
            }
            self.nav.marked.insert(node);
        }
        self.nav.anchor = Some(node);
        self.selected = Some(node);
        self.menu = None;
        self.move_tree_cursor(node, cx);
        cx.notify();
    }

    /// Shift+click: marks the visible rows from the anchor to `node`, replacing the marks.
    /// The anchor stays, so the next Shift+click stretches from the same row.
    pub(super) fn tree_mark_range(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let rows = self.tree_rows(cx);
        let find = |wanted: NodeId| rows.iter().position(|row| *row == Some(wanted));
        let Some(to) = find(node) else {
            return;
        };
        let anchor = self
            .nav
            .anchor
            .filter(|a| find(*a).is_some())
            .unwrap_or(node);
        let from = find(anchor).unwrap_or(to);
        self.nav.marked = rows[from.min(to)..=from.max(to)]
            .iter()
            .flatten()
            .copied()
            .filter(|row| *row != NodeId::ROOT)
            .collect();
        self.nav.anchor = Some(anchor);
        self.selected = Some(node);
        self.menu = None;
        self.move_tree_cursor(node, cx);
        cx.notify();
    }

    /// Keys the tree leaves to the shell: Shift+Up and Shift+Down mark a run, Escape clears.
    /// Returns whether the key was used.
    pub(super) fn tree_mark_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        match key.key.as_str() {
            "escape" if !self.nav.marked.is_empty() => {
                self.clear_marks(cx);
                true
            }
            "up" | "down" if key.modifiers.shift => {
                let rows = self.tree_rows(cx);
                let Some(at) = self.tree_state.as_ref().and_then(|state| {
                    let item = state.read(cx).selected_item()?;
                    let node = node_of(&item.id)?;
                    rows.iter().position(|row| *row == Some(node))
                }) else {
                    return true;
                };
                let next = if key.key == "up" {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(rows.len() - 1)
                };
                let (Some(from), Some(to)) = (rows[at], rows[next]) else {
                    return true;
                };
                if self.nav.marked.is_empty() {
                    self.nav.anchor = Some(from);
                }
                self.tree_mark_range(to, cx);
                if let Some(state) = self.tree_state.clone() {
                    state.update(cx, |tree, _| {
                        tree.scroll_to_item(next, ScrollStrategy::Nearest);
                    });
                }
                true
            }
            _ => false,
        }
    }
}

fn node_of(id: &str) -> Option<NodeId> {
    id.parse::<usize>().ok().and_then(NodeId::from_index)
}
