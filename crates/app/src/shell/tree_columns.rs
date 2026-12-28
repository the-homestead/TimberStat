//! Column widths and drag handles for the Files tree rows.
//!
//! The tree draws the name column and six more to its right. The header has a handle on the
//! right edge of every column: drag it, or focus it and press Left or Right, to resize the
//! column; double-click it, or press Enter, to put the width back. Until something is resized
//! the name column takes whatever is left. After that it has a width of its own, so every
//! edge stays under the pointer that drags it. Every column stays visible: when the row runs
//! out of room the columns give way down to their minimum width instead of being left out.

use gpui_kit::*;

use timberstat_core::config::{self, DEFAULT_TREE_COLUMN_WIDTHS};

use crate::shell::{Shell, widget_bodies::SCROLL_GUTTER_PX};

/// Number of columns beside the name column.
pub const COLUMNS: usize = DEFAULT_TREE_COLUMN_WIDTHS.len();
/// The name column, where a column is given by number.
pub const NAME: usize = COLUMNS;
/// Narrowest and widest a column may be made.
const MIN_WIDTH: f32 = 40.0;
const MAX_WIDTH: f32 = 400.0;
/// Narrowest and widest the name column may be made.
pub const NAME_MIN: f32 = 110.0;
const NAME_MAX: f32 = 2_000.0;
/// The handle after each column, and the space before the first.
pub const DIVIDER: f32 = 8.0;
/// How far one key press moves an edge.
const KEY_STEP: f32 = 16.0;

/// Narrowest the six columns and their dividers can be.
fn min_used() -> f32 {
    COLUMNS as f32 * (MIN_WIDTH + DIVIDER)
}

/// Room taken by a set of columns and their dividers.
fn used(widths: &[f32; COLUMNS]) -> f32 {
    widths.iter().map(|width| width + DIVIDER).sum()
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
    /// Width of each column. No column is ever left out.
    pub widths: [f32; COLUMNS],
    /// Width of the name column.
    pub name: f32,
    /// Widest the name column can be while every column keeps its minimum width.
    name_cap: f32,
    /// Room for the name column and all six columns with their dividers.
    budget: f32,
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

    /// The widths to draw in a tree `room` pixels wide. Every column stays; if the row is
    /// too wide, columns give way from the right down to their minimum width. A column being
    /// dragged is kept whole so its edge stays under the pointer, and the name column gives
    /// way only after the columns.
    pub fn fit(&self, room: f32) -> Fit {
        let dragged = self.drag.map(|drag| drag.column);
        let budget = (room - 2.0 * DIVIDER - SCROLL_GUTTER_PX).max(0.0);
        let name_cap = (budget - min_used()).max(NAME_MIN);
        let mut widths = self.widths;
        let mut name = match self.name {
            Some(name) => name.clamp(NAME_MIN, NAME_MAX),
            None => (budget - used(&widths)).max(NAME_MIN),
        };
        let mut excess = used(&widths) + name - budget;
        let mut trim = |column: usize, excess: &mut f32| {
            let give = (widths[column] - MIN_WIDTH).max(0.0).min(*excess);
            widths[column] -= give;
            *excess -= give;
        };
        if excess > 0.0 {
            if let Some(column) = dragged.filter(|column| *column < COLUMNS) {
                for right in (column + 1..COLUMNS).rev() {
                    trim(right, &mut excess);
                }
                if excess > 0.0 {
                    trim(column, &mut excess);
                }
            }
            for column in (0..COLUMNS).rev() {
                if Some(column) != dragged && excess > 0.0 {
                    trim(column, &mut excess);
                }
            }
            if excess > 0.0 {
                let give = (name - NAME_MIN).max(0.0).min(excess);
                name -= give;
            }
        }
        Fit {
            widths,
            name,
            name_cap,
            budget,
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
            origin_width: fit.widths.get(column).copied().unwrap_or(fit.name),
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
        let from = fit.widths.get(column).copied().unwrap_or(fit.name);
        let step = if wider { KEY_STEP } else { -KEY_STEP };
        self.set_width(column, from + step, fit)
    }

    /// Sets a width, and gives the name column the width it has on screen, so that no other
    /// edge moves by itself. A column is capped so that every other column still fits,
    /// leaving the columns to its right to give way first when its edge is dragged wider.
    fn set_width(&mut self, column: usize, width: f32, fit: Fit) -> bool {
        let before = (self.widths, self.name);
        if column == NAME {
            self.name = Some(width.clamp(NAME_MIN, fit.name_cap.min(NAME_MAX)));
        } else {
            let name = *self.name.get_or_insert(fit.name);
            let left: f32 = (0..column).map(|index| fit.widths[index] + DIVIDER).sum();
            let right: f32 = (column + 1..COLUMNS).map(|_| MIN_WIDTH + DIVIDER).sum();
            let most = (fit.budget - name - left - right - DIVIDER).max(MIN_WIDTH);
            self.widths[column] = width.clamp(MIN_WIDTH, most.min(MAX_WIDTH));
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
    use super::{
        COLUMNS, DEFAULT_TREE_COLUMN_WIDTHS, KEY_STEP, MIN_WIDTH, NAME, NAME_MIN, TreeColumns,
    };

    const WIDTHS: [f32; COLUMNS] = DEFAULT_TREE_COLUMN_WIDTHS;

    fn shown(fit: &super::Fit) -> Vec<usize> {
        (0..COLUMNS).filter(|i| fit.widths[*i] > 0.0).collect()
    }

    #[test]
    fn every_column_stays_when_the_room_is_tight() {
        let columns = TreeColumns::from_saved(&WIDTHS);
        for room in [900.0, 530.0, 100.0] {
            let fit = columns.fit(room);
            assert_eq!(shown(&fit), (0..COLUMNS).collect::<Vec<_>>());
            assert!(fit.widths.iter().all(|width| *width >= MIN_WIDTH));
            assert!(fit.name >= NAME_MIN);
        }
        let roomy = columns.fit(900.0);
        assert_eq!(roomy.widths, WIDTHS);
        let tight = columns.fit(530.0);
        assert_eq!(tight.widths[2], WIDTHS[2], "On-disk keeps its width");
        assert_eq!(tight.widths[5], MIN_WIDTH, "Ext gives way first");
    }

    #[test]
    fn dragging_the_folder_edge_sizes_the_folder_column() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        let fit = columns.fit(530.0);
        columns.start_drag(NAME, 100.0, fit);
        assert!(!columns.drag_to(100.0) || columns.name == Some(fit.name));
        assert!(columns.drag_to(160.0));
        let wide = columns.fit(530.0);
        assert_eq!(wide.name, fit.name + 60.0);
        assert_eq!(shown(&wide), (0..COLUMNS).collect::<Vec<_>>());
        assert!(wide.widths.iter().all(|width| *width >= MIN_WIDTH));
        // Past the panel's edge it stops with every column still shown at its minimum.
        columns.drag_to(5_000.0);
        let narrowest = columns.fit(530.0);
        assert_eq!(shown(&narrowest), (0..COLUMNS).collect::<Vec<_>>());
        assert!(narrowest.widths.iter().all(|width| *width == MIN_WIDTH));
        assert_eq!(narrowest.name, fit.name_cap);
        // Dragged back, the other columns return.
        columns.drag_to(60.0);
        assert_eq!(shown(&columns.fit(530.0)).len(), COLUMNS);
        columns.end_drag();
        assert!(columns.reset(NAME));
        assert_eq!(columns.fit(530.0), fit);
    }

    #[test]
    fn widening_a_column_keeps_the_on_disk_column_visible() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        let fit = columns.fit(900.0);
        columns.start_drag(4, 100.0, fit);
        assert!(columns.drag_to(300.0));
        let wide = columns.fit(900.0);
        assert_eq!(shown(&wide), (0..COLUMNS).collect::<Vec<_>>());
        assert_eq!(
            wide.widths[2], WIDTHS[2],
            "On-disk is neither hidden nor squeezed"
        );
        assert!(wide.widths.iter().all(|width| *width >= MIN_WIDTH));
        assert!(wide.widths[5] < WIDTHS[5], "Ext gives way to the right");
    }

    #[test]
    fn resizing_another_column_leaves_the_folder_column_alone() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        let fit = columns.fit(900.0);
        assert!(columns.step(0, false, fit));
        let after = columns.fit(900.0);
        assert_eq!(after.name, fit.name);
        assert_eq!(after.widths[0], WIDTHS[0] - KEY_STEP);
        assert_eq!(after.widths[1..], WIDTHS[1..]);
    }

    #[test]
    fn the_folder_width_is_saved_and_old_files_still_load() {
        let mut columns = TreeColumns::from_saved(&WIDTHS);
        assert_eq!(columns.saved(), WIDTHS);
        let fit = columns.fit(900.0);
        columns.step(NAME, false, fit);
        let again = TreeColumns::from_saved(&columns.saved());
        assert_eq!(again.name, Some(fit.name - KEY_STEP));
        assert_eq!(again.widths, WIDTHS);
    }
}
