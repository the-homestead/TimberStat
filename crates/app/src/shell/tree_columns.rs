//! Column widths and drag handles for the Files tree rows.
//!
//! The tree draws six numeric columns to the right of the name column. Each one's width is
//! kept in [`TreeColumns`] and drawn by a single row. The header gets a drag handle on each
//! divider: drag to widen a column, double-click to reset it. The name column takes whatever
//! is left.

use gpui_kit::*;

use timberstat_core::config::{self, DEFAULT_TREE_COLUMN_WIDTHS};

use crate::shell::Shell;

/// Number of resizable columns (the name column is not one).
pub const COLUMNS: usize = DEFAULT_TREE_COLUMN_WIDTHS.len();
/// Minimum width a column may be dragged down to.
pub const MIN_WIDTH: f32 = 40.0;
/// Maximum width a column may be dragged up to.
pub const MAX_WIDTH: f32 = 400.0;

/// Widths of the six columns, with the drag in progress.
#[derive(Debug, Clone)]
pub struct TreeColumns {
    widths: [f32; COLUMNS],
    drag: Option<Drag>,
}

/// A column being dragged. `origin_x` is where the drag started, `origin_width` the column's
/// width then.
#[derive(Debug, Clone, Copy)]
struct Drag {
    column: usize,
    origin_x: f32,
    origin_width: f32,
}

impl TreeColumns {
    /// Builds the widths from the saved config: six finite values, or the defaults.
    pub fn from_saved(saved: &[f32]) -> Self {
        let mut widths = DEFAULT_TREE_COLUMN_WIDTHS;
        if saved.len() == COLUMNS && saved.iter().all(|w| w.is_finite()) {
            for (slot, width) in widths.iter_mut().zip(saved) {
                *slot = width.clamp(MIN_WIDTH, MAX_WIDTH);
            }
        }
        Self { widths, drag: None }
    }

    pub fn widths(&self) -> [f32; COLUMNS] {
        self.widths
    }

    /// True while a column is being dragged.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Starts dragging `column` from screen x `x`.
    pub fn start_drag(&mut self, column: usize, x: f32) {
        self.drag = Some(Drag {
            column,
            origin_x: x,
            origin_width: self.widths[column],
        });
    }

    /// Moves the drag to screen x `x`. Returns true when a width changed.
    pub fn drag_to(&mut self, x: f32) -> bool {
        let Some(drag) = self.drag else {
            return false;
        };
        let width = (drag.origin_width + x - drag.origin_x).clamp(MIN_WIDTH, MAX_WIDTH);
        if width == self.widths[drag.column] {
            return false;
        }
        self.widths[drag.column] = width;
        true
    }

    /// Ends the drag, dropping its state.
    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Puts `column` back to its default width. Returns true when it changed.
    pub fn reset(&mut self, column: usize) -> bool {
        let default = DEFAULT_TREE_COLUMN_WIDTHS[column];
        if self.widths[column] == default {
            return false;
        }
        self.widths[column] = default;
        true
    }
}

impl Shell {
    /// Widths to draw the tree rows with.
    pub fn tree_column_widths(&self) -> [f32; COLUMNS] {
        self.tree_columns.widths()
    }

    /// Moves a column drag to screen x `x`.
    pub(super) fn tree_column_drag(&mut self, x: f32, cx: &mut Context<Self>) {
        if self.tree_columns.drag_to(x) {
            cx.notify();
        }
    }

    /// Finishes a column drag, saving the widths.
    pub(super) fn tree_column_end_drag(&mut self, cx: &mut Context<Self>) {
        if !self.tree_columns.dragging() {
            return;
        }
        self.tree_columns.end_drag();
        self.save_tree_column_widths(cx);
        cx.notify();
    }

    /// Puts a column back to its default width and saves.
    pub(super) fn tree_column_reset(&mut self, column: usize, cx: &mut Context<Self>) {
        if !self.tree_columns.reset(column) {
            return;
        }
        self.save_tree_column_widths(cx);
        cx.notify();
    }

    fn save_tree_column_widths(&self, cx: &mut Context<Self>) {
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) =
                    config::store_tree_column_widths(&path, &self.tree_columns.widths())
                {
                    tracing::error!(%error, "column widths changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "column widths changed but no config path is available")
            }
        }
        cx.notify();
    }
}

/// Marker for an active Files-tree column resize drag.
pub(super) struct TreeColumnDrag;

/// No floating preview: the column itself follows the pointer.
pub(super) struct ColumnDragPreview;

impl Render for ColumnDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_0()
    }
}
