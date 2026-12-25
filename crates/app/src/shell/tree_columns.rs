//! Column widths and drag handles for the Files tree rows.
//!
//! The tree draws the name column and six more to its right. The header has a handle on the
//! right edge of every column: drag it, or focus it and press Left or Right, to resize the
//! column; double-click it, or press Enter, to put the width back. Until something is resized
//! the name column takes whatever is left. After that it has a width of its own, so every
//! edge stays under the pointer that drags it.

use gpui_kit::*;

use timberstat_core::config::{self, DEFAULT_TREE_COLUMN_WIDTHS};

use crate::shell::{Shell, widget_bodies::SCROLL_GUTTER_PX};
use crate::tree_model::Column;

/// Number of columns beside the name column.
pub const COLUMNS: usize = DEFAULT_TREE_COLUMN_WIDTHS.len();
/// The name column, where a column is given by number.
pub const NAME: usize = COLUMNS;
/// The Size column. It is always shown.
const SIZE: usize = 1;
/// Narrowest and widest a column may be made.
const MIN_WIDTH: f32 = 40.0;
const MAX_WIDTH: f32 = 400.0;
/// Narrowest and widest the name column may be made.
pub const NAME_MIN: f32 = 110.0;
const NAME_MAX: f32 = 2_000.0;
/// Room an unsized name column asks for before the other columns get any.
const NAME_ROOM: f32 = 200.0;
/// The handle after each column, and the space before the first.
pub const DIVIDER: f32 = 8.0;
/// How far one key press moves an edge.
const KEY_STEP: f32 = 16.0;

/// The column numbers that the tree's sort columns have here.
fn column_index(column: Column) -> usize {
    match column {
        Column::Name => NAME,
        Column::Percent => 0,
        Column::Size => SIZE,
        Column::OnDisk => 2,
        Column::Items => 3,
        Column::Modified => 4,
        Column::Extension => 5,
    }
}

pub fn title(column: usize) -> &'static str {
    [
        "% parent",
        "Size",
        "On-disk",
        "Items",
        "Modified",
        "Extension",
    ]
    .get(column)
    .copied()
    .unwrap_or("Folder")
}

/// The widths to draw one frame with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// Width of each column, 0 for one that is left out.
    pub widths: [f32; COLUMNS],
    /// Width of the name column.
    pub name: f32,
    /// Widest the name column could be with only the columns that always stay.
    name_cap: f32,
}

/// Widths of the columns, with the drag in progress.
#[derive(Debug, Clone)]
pub struct TreeColumns {
    widths: [f32; COLUMNS],
    /// The name column's own width, once something was resized.
    name: Option<f32>,
    drag: Option<Drag>,
}

/// A column being dragged. `origin_x` is where the drag started, `origin_width` the column's
/// width then, and `fit` what was on screen.
#[derive(Debug, Clone, Copy)]
struct Drag {
    column: usize,
    origin_x: f32,
    origin_width: f32,
    fit: Fit,
}

impl TreeColumns {
    /// Builds the widths from the saved config: six finite values and maybe a seventh for the
    /// name column, or the defaults.
    pub fn from_saved(saved: &[f32]) -> Self {
        let mut widths = DEFAULT_TREE_COLUMN_WIDTHS;
        let mut name = None;
        if matches!(saved.len(), COLUMNS | 7) && saved.iter().all(|w| w.is_finite()) {
            for (slot, width) in widths.iter_mut().zip(saved) {
                *slot = width.clamp(MIN_WIDTH, MAX_WIDTH);
            }
            name = saved.get(NAME).map(|w| w.clamp(NAME_MIN, NAME_MAX));
        }
        Self {
            widths,
            name,
            drag: None,
        }
    }

    /// The widths as they are saved.
    fn saved(&self) -> Vec<f32> {
        self.widths.into_iter().chain(self.name).collect()
    }

    /// The widths to draw in a tree `room` pixels wide. When the names would be cut short,
    /// whole columns are left out, from the right. Size stays, and so do the column the rows
    /// are sorted by and the one being dragged.
    pub fn fit(&self, room: f32, sorted: Column) -> Fit {
        let sorted = column_index(sorted);
        let dragged = self.drag.map(|drag| drag.column);
        let stays = |column: usize| column == SIZE || column == sorted || Some(column) == dragged;
        let room = room - 2.0 * DIVIDER - SCROLL_GUTTER_PX;
        let used = |widths: &[f32; COLUMNS]| -> f32 {
            widths
                .iter()
                .filter(|w| **w > 0.0)
                .map(|w| w + DIVIDER)
                .sum()
        };
        let mut widths = self.widths;
        let mut fewest = self.widths;
        for column in (0..COLUMNS).rev().filter(|column| !stays(*column)) {
            if room - used(&widths) < self.name.unwrap_or(NAME_ROOM) {
                widths[column] = 0.0;
            }
            fewest[column] = 0.0;
        }
        let left = room - used(&widths);
        Fit {
            widths,
            name: self.name.map_or(left, |name| name.min(left)).max(NAME_MIN),
            name_cap: (room - used(&fewest)).max(NAME_MIN),
        }
    }

    /// True while a column is being dragged.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Starts dragging the right edge of `column` from screen x `x`.
    pub fn start_drag(&mut self, column: usize, x: f32, fit: Fit) {
        self.drag = Some(Drag {
            column,
            origin_x: x,
            origin_width: self.widths.get(column).copied().unwrap_or(fit.name),
            fit,
        });
    }

    /// Moves the drag to screen x `x`. Returns true when a width changed.
    pub fn drag_to(&mut self, x: f32) -> bool {
        let Some(drag) = self.drag else {
            return false;
        };
        self.set_width(drag.column, drag.origin_width + x - drag.origin_x, drag.fit)
    }

    /// Moves the right edge of `column` by one key step.
    fn step(&mut self, column: usize, wider: bool, fit: Fit) -> bool {
        let from = self.widths.get(column).copied().unwrap_or(fit.name);
        let step = if wider { KEY_STEP } else { -KEY_STEP };
        self.set_width(column, from + step, fit)
    }

    /// Sets a width, and gives the name column the width it has on screen, so that no other
    /// edge moves by itself.
    fn set_width(&mut self, column: usize, width: f32, fit: Fit) -> bool {
        let before = (self.widths, self.name);
        if column == NAME {
            self.name = Some(width.clamp(NAME_MIN, fit.name_cap.min(NAME_MAX)));
        } else {
            self.widths[column] = width.clamp(MIN_WIDTH, MAX_WIDTH);
            self.name.get_or_insert(fit.name);
        }
        before != (self.widths, self.name)
    }

    /// Ends the drag, dropping its state.
    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Puts `column` back to its default width. The name column goes back to taking what is
    /// left. Returns true when something changed.
    pub fn reset(&mut self, column: usize) -> bool {
        let before = (self.widths, self.name);
        match self.widths.get_mut(column) {
            Some(width) => *width = DEFAULT_TREE_COLUMN_WIDTHS[column],
            None => self.name = None,
        }
        before != (self.widths, self.name)
    }
}

impl Shell {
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

    /// A key press on the handle of `column`. Returns true when the key was used.
    pub(super) fn tree_column_key(
        &mut self,
        column: usize,
        key: &str,
        fit: Fit,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "left" | "right" => {
                if self.tree_columns.step(column, key == "right", fit) {
                    self.save_tree_column_widths(cx);
                }
            }
            "enter" => self.tree_column_reset(column, cx),
            _ => return false,
        }
        true
    }

    fn save_tree_column_widths(&self, cx: &mut Context<Self>) {
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) =
                    config::store_tree_column_widths(&path, &self.tree_columns.saved())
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

#[cfg(test)]
mod tests {
    use super::{COLUMNS, Column, DEFAULT_TREE_COLUMN_WIDTHS, KEY_STEP, NAME, SIZE, TreeColumns};

    const WIDTHS: [f32; COLUMNS] = DEFAULT_TREE_COLUMN_WIDTHS;

    fn shown(columns: &TreeColumns, room: f32, sorted: Column) -> Vec<usize> {
        let fit = columns.fit(room, sorted);
        (0..COLUMNS).filter(|i| fit.widths[*i] > 0.0).collect()
    }

    #[test]
    fn columns_give_way_to_the_name_from_the_right() {
        let columns = TreeColumns::from_saved(&WIDTHS);
        assert_eq!(shown(&columns, 900.0, Column::Size), [0, 1, 2, 3, 4, 5]);
        assert_eq!(shown(&columns, 530.0, Column::Size), [0, 1, 2, 3]);
        assert_eq!(shown(&columns, 100.0, Column::Size), [SIZE]);
        // The Modified column stays while the tree is sorted by it.
        assert_eq!(shown(&columns, 100.0, Column::Modified), [SIZE, 4]);
    }

    #[test]
    fn dragging_the_folder_edge_sizes_the_folder_column() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        let fit = columns.fit(530.0, Column::Size);
        columns.start_drag(NAME, 100.0, fit);
        assert!(!columns.drag_to(100.0) || columns.name == Some(fit.name));
        assert!(columns.drag_to(160.0));
        let wide = columns.fit(530.0, Column::Size);
        assert_eq!(wide.name, fit.name + 60.0);
        assert!(
            shown(&columns, 530.0, Column::Size).len() < 4,
            "a column made room"
        );
        // Past the panel's edge it stops where Size still fits.
        columns.drag_to(5_000.0);
        assert_eq!(shown(&columns, 530.0, Column::Size), [SIZE]);
        assert_eq!(columns.fit(530.0, Column::Size).name, fit.name_cap);
        // Dragged back, the other columns return.
        columns.drag_to(60.0);
        assert!(shown(&columns, 530.0, Column::Size).len() >= 4);
        columns.end_drag();
        assert!(columns.reset(NAME));
        assert_eq!(columns.fit(530.0, Column::Size), fit);
    }

    #[test]
    fn resizing_another_column_leaves_the_folder_column_alone() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        let fit = columns.fit(900.0, Column::Size);
        assert!(columns.step(0, false, fit));
        let after = columns.fit(900.0, Column::Size);
        assert_eq!(after.name, fit.name);
        assert_eq!(after.widths[0], WIDTHS[0] - KEY_STEP);
        assert_eq!(after.widths[1..], WIDTHS[1..]);
    }

    #[test]
    fn the_folder_width_is_saved_and_old_files_still_load() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        assert_eq!(columns.saved(), WIDTHS);
        let fit = columns.fit(900.0, Column::Size);
        columns.step(NAME, false, fit);
        let again = TreeColumns::from_saved(&columns.saved());
        assert_eq!(again.name, Some(fit.name - KEY_STEP));
        assert_eq!(again.widths, WIDTHS);
    }
}
