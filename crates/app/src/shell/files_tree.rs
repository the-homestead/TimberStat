//! The Files tab: the folder tree in the WizTree layout. Rows come from the scanned tree, cut
//! down by the search and the Hidden setting, sorted by the chosen column, and built only for
//! the folders that are open. A closed folder holds one placeholder row, so its toggle shows.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    IconName,
    list::ListItem,
    tree::{TreeItem, TreeState, tree},
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use super::{
    Shell,
    tree_columns::{self, DIVIDER, Fit},
    widgets::*,
};
use crate::search::Query;
use crate::{
    explore::{self, Basis, Level, Row},
    extensions::extension_of,
    scan::{format_bytes, format_count},
    tree_model::{self, Column, FileKind, Sort},
};

/// The settings the Files tab is built from, borrowed from the shell.
pub struct TreeView<'a> {
    pub query: &'a Query,
    pub sort: Sort,
    pub show_hidden: bool,
    /// Folders the user has opened. Only these get their children built.
    pub expanded: &'a HashSet<NodeId>,
}

/// Every row of the Files tab for `view`. While a search is active, only matching rows and the
/// folders that hold them are listed, at any depth, and those folders open.
pub fn tree_items(files: &FileTree, view: &TreeView) -> Vec<TreeItem> {
    let searching = view.query.is_active();
    let keep = |node: NodeId| {
        (view.show_hidden || !tree_model::is_hidden(files, node))
            && (!searching || view.query.shows(node))
    };
    let descend = |node: NodeId| {
        view.expanded.contains(&node) || (searching && view.query.contains_hit(node))
    };
    let level = explore::filtered_level(files, NodeId::ROOT, view.sort, &keep, &descend);
    level_items(files, &level, view)
}

fn level_items(files: &FileTree, level: &Level, view: &TreeView) -> Vec<TreeItem> {
    level
        .rows
        .iter()
        .map(|row| row_item(files, row, view))
        .collect()
}

fn row_item(files: &FileTree, row: &Row, view: &TreeView) -> TreeItem {
    let node = row.child.node;
    let mut item = TreeItem::new(node.index().to_string(), row.child.name.clone())
        .expanded(row.below.is_some());
    if let Some(below) = &row.below {
        item = item.children(level_items(files, below, view));
    } else if row.child.is_dir && !view.query.is_active() && files.children(node).next().is_some() {
        // A closed folder needs one child to show its toggle. The real rows are built on open.
        item = item
            .child(TreeItem::new(format!("pending-{}", node.index()), "Loading…").disabled(true));
    }
    item
}

/// Height of the column header above the folder tree, in pixels.
const TREE_HEADER_PX: f32 = 24.0;
/// Extra indent per tree level, in pixels.
const INDENT_PX: f32 = 14.0;
/// One tree line: the name cell, then the six number cells. The header and every row are built
/// here, so their columns always line up. The header gets a handle on every column's right edge.
fn line<E: Styled + IntoElement>(
    name: E,
    cells: [E; 6],
    fit: Fit,
    handle: &Entity<Shell>,
    p: Palette,
    resizable: bool,
) -> Div {
    let edge = |column: usize| {
        if resizable {
            resize_handle(column, fit, handle, p).into_any_element()
        } else {
            div().w(px(DIVIDER)).flex_shrink_0().into_any_element()
        }
    };
    let mut row = div()
        .h_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .pl(px(DIVIDER))
        .pr(px(super::widget_bodies::SCROLL_GUTTER_PX))
        .child(
            name.w(px(fit.name))
                .min_w(px(tree_columns::NAME_MIN))
                .overflow_hidden(),
        )
        .child(edge(tree_columns::NAME));
    for (column, cell) in cells.into_iter().enumerate() {
        let width = fit.widths[column];
        if width <= 0.0 {
            continue;
        }
        row = row
            .child(
                cell.flex_shrink_0()
                    .w(px(width))
                    .px_1()
                    .border_l_1()
                    .border_color(p.border)
                    .text_right()
                    .truncate(),
            )
            .child(edge(column));
    }
    row
}

/// The handle on the right edge of a column: drag, arrow keys, double-click or Enter to reset.
fn resize_handle(column: usize, fit: Fit, handle: &Entity<Shell>, p: Palette) -> Stateful<Div> {
    let moved = handle.clone();
    let released = handle.clone();
    let released_outside = handle.clone();
    let keys = handle.clone();
    let handle = handle.clone();
    let title = tree_columns::title(column);
    let width = fit.widths.get(column).copied().unwrap_or(fit.name);
    div()
        .id(("tree-column-resize", column))
        .test_support()
        .w(px(DIVIDER))
        .h_full()
        .flex_shrink_0()
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .tab_index(0)
        .role(Role::Splitter)
        .aria_label(format!(
            "{title} column, {width:.0} pixels wide. Left and Right resize it, Enter resets it."
        ))
        .rounded(p.radius_sm)
        .hover(|style| style.bg(p.focus.opacity(0.5)))
        .focus_visible(move |style| style.bg(p.focus))
        // A line to grab, so the edge is seen without hovering.
        .child(div().w(px(2.0)).h_full().bg(p.border))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let key = event.keystroke.key.clone();
            if keys.update(cx, |shell, cx| shell.tree_column_key(column, &key, fit, cx)) {
                cx.stop_propagation();
            }
        })
        // Drag moves stay with this handle even after the pointer leaves it.
        .on_drag_move::<tree_columns::TreeColumnDrag>(
            move |event: &DragMoveEvent<tree_columns::TreeColumnDrag>, _, cx| {
                moved.update(cx, |shell, cx| {
                    shell.tree_column_drag(f32::from(event.event.position.x), cx)
                });
            },
        )
        .on_drag(tree_columns::TreeColumnDrag, |_, _, _, cx| {
            cx.new(|_| tree_columns::ColumnDragPreview)
        })
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            handle.update(cx, |shell, cx| {
                if shell.tree_columns.dragging() {
                    shell.tree_column_end_drag(cx);
                }
                if event.click_count == 2 {
                    shell.tree_column_reset(column, cx);
                } else {
                    shell
                        .tree_columns
                        .start_drag(column, f32::from(event.position.x), fit);
                }
                cx.notify();
            });
            cx.stop_propagation();
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            released.update(cx, |shell, cx| shell.tree_column_end_drag(cx));
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            released_outside.update(cx, |shell, cx| shell.tree_column_end_drag(cx));
        })
}

/// A header cell that sorts the tree by `column` when clicked. The active column shows its
/// direction.
fn sort_header(
    label: &str,
    column: Column,
    sort: Sort,
    handle: &Entity<Shell>,
) -> impl Styled + IntoElement {
    let mark = match (sort.column == column, sort.descending) {
        (true, true) => " ▼",
        (true, false) => " ▲",
        _ => "",
    };
    let handle = handle.clone();
    div()
        .id(("tree-sort", column as usize))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| {
            handle.update(cx, |shell, cx| shell.set_tree_sort(column, cx));
        })
        .child(format!("{label}{mark}"))
}

/// The folder tree in the WizTree layout: the name, then % of parent, size, on-disk size, item
/// count, modification date and extension. Clicking a folder makes it the focus of the graphs.
/// How the Files tree draws this frame.
pub struct FilesLook {
    pub height: f32,
    pub sort: Sort,
    /// Items marked with Ctrl+click, drawn as selected.
    pub marked: Arc<std::collections::BTreeSet<NodeId>>,
}

pub fn files_view(
    state: &Entity<TreeState>,
    files: Arc<FileTree>,
    p: Palette,
    handle: Entity<Shell>,
    fit: Fit,
    look: FilesLook,
) -> Div {
    let FilesLook {
        height,
        sort,
        marked,
    } = look;
    let on_disk = explore::allocated_known(&files);
    // The list needs a definite pixel height. Percentage heights through the absolute boxes
    // above resolved to 0 px (measured), which drew the header and no rows.
    // Two pixels go to the box's top and bottom border.
    let list_h = (height - TREE_HEADER_PX - 2.0).max(0.0);
    let menu_handle = handle.clone();
    let key_handle = handle.clone();
    let header = line(
        sort_header("Folder", Column::Name, sort, &handle),
        [
            sort_header("% parent", Column::Percent, sort, &handle),
            sort_header("Size", Column::Size, sort, &handle),
            sort_header("On-disk", Column::OnDisk, sort, &handle),
            sort_header("Items", Column::Items, sort, &handle),
            sort_header("Modified", Column::Modified, sort, &handle),
            sort_header("Ext", Column::Extension, sort, &handle),
        ],
        fit,
        &handle,
        p,
        true,
    )
    .absolute()
    .top_0()
    .left_0()
    .right_0()
    .h(px(TREE_HEADER_PX))
    .text_xs()
    .text_color(p.muted_foreground)
    .border_b_1()
    .border_color(p.border)
    .id("tree-header")
    .debug_selector(|| "tree-header".into())
    .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
        let at = event.position;
        menu_handle.update(cx, |shell, cx| shell.open_columns_menu(at, cx));
        cx.stop_propagation();
    });
    let list = div()
        .absolute()
        .top(px(TREE_HEADER_PX))
        .left_0()
        .right_0()
        .h(px(list_h))
        .child(tree(state, move |ix, entry, selected, _window, _cx| {
            // The line owns all horizontal spacing, so the item adds none.
            let node = entry
                .item()
                .id
                .parse::<usize>()
                .ok()
                .and_then(NodeId::from_index);
            let Some(node) = node else {
                // The loading placeholder has no node.
                let label = entry.item().label.to_string();
                return ListItem::new(ix)
                    .selected(selected)
                    .pl(px(0.))
                    .pr(px(0.))
                    .child(line(
                        div().text_color(p.muted_foreground).child(label),
                        [div(), div(), div(), div(), div(), div()],
                        fit,
                        &handle,
                        p,
                        false,
                    ));
            };
            let is_marked = marked.contains(&node);
            // While rows are marked only they are filled; the keyboard's row, if it is not one
            // of them, keeps an outline.
            let cursor_only = selected && !is_marked && !marked.is_empty();
            let mut row = ListItem::new(ix)
                .selected(is_marked || (selected && marked.is_empty()))
                .pl(px(0.))
                .pr(px(0.));
            let icon = icon_for(&files, node, entry.is_expanded());
            let handle_click = handle.clone();
            // Ctrl+click and Shift+click mark several rows; a plain click selects or opens one.
            row = row.on_click(move |event: &ClickEvent, _, cx| {
                let modifiers = event.modifiers();
                if modifiers.shift {
                    // The tree would open or close a folder on the same click.
                    cx.stop_propagation();
                    handle_click.update(cx, |shell, cx| shell.tree_mark_range(node, cx));
                } else if modifiers.secondary(cx) {
                    cx.stop_propagation();
                    handle_click.update(cx, |shell, cx| shell.tree_toggle_mark(node, cx));
                } else {
                    handle_click.update(cx, |shell, cx| shell.tree_row_click(node, cx));
                }
            });
            let drag = drag_payload(&files, &marked, node);
            let geom = RowGeom {
                icon,
                on_disk,
                depth: entry.depth(),
                p,
                fit,
                handle: handle.clone(),
            };
            let cells = tree_cells(
                &files,
                node,
                geom,
                RowInteraction {
                    handle: handle.clone(),
                    drag,
                },
            );
            row.child(mark_frame(cells, is_marked, cursor_only, p))
        }));
    // Header and list share one bordered box, so both start at the same x.
    div()
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let key = event.keystroke.clone();
            if key_handle.update(cx, |shell, cx| shell.tree_mark_key(&key, cx)) {
                cx.stop_propagation();
            }
        })
        .relative()
        .w_full()
        .h(px(height))
        .border_1()
        .border_color(p.border)
        .rounded(p.radius_lg)
        .overflow_hidden()
        .child(header)
        .child(list)
}

/// The mark's bar and the keyboard cursor's outline, both drawn over the row so nothing moves.
fn mark_frame(cells: Div, marked: bool, cursor_only: bool, p: Palette) -> Div {
    cells
        .relative()
        .when(marked, |row| {
            row.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .bg(p.focus),
            )
        })
        .when(cursor_only, |row| {
            row.child(
                div()
                    .absolute()
                    .size_full()
                    .top_0()
                    .left_0()
                    .border_1()
                    .border_color(p.focus),
            )
        })
}

/// A folder gets the open or closed folder icon by its state. A file gets the icon of its kind.
fn icon_for(files: &FileTree, node: NodeId, expanded: bool) -> AnyElement {
    let Some(entry) = files.node(node) else {
        return IconName::File.into();
    };
    if entry.kind() == EntryKind::Directory {
        let folder = if expanded {
            IconName::FolderOpen
        } else {
            IconName::Folder
        };
        return folder.into();
    }
    let glyph = match tree_model::file_kind(files.name(node).unwrap_or_default()) {
        FileKind::Archive => Glyph::FileArchive,
        FileKind::Image => Glyph::FileImage,
        FileKind::Audio => Glyph::FileMusic,
        FileKind::Video => Glyph::FilePlay,
        FileKind::Code => Glyph::FileCode,
        FileKind::Document => Glyph::FileText,
        FileKind::Sheet => Glyph::FileSpreadsheet,
        FileKind::Other => return IconName::File.into(),
    };
    Icon::new(glyph).into()
}

/// Pointer behavior shared by every row. Grouping it keeps the cell builder's arity bounded.
struct RowInteraction {
    handle: Entity<Shell>,
    /// What dragging this row carries: the marked items when the row is one of them.
    drag: super::navigation::DraggedItems,
}

/// How a row is drawn: its icon, nesting depth, palette and the current column widths.
struct RowGeom {
    icon: AnyElement,
    on_disk: bool,
    depth: usize,
    p: Palette,
    fit: Fit,
    handle: Entity<Shell>,
}

fn drag_payload(
    files: &FileTree,
    marked: &std::collections::BTreeSet<NodeId>,
    node: NodeId,
) -> super::navigation::DraggedItems {
    let nodes: Vec<NodeId> = if marked.len() > 1 && marked.contains(&node) {
        marked.iter().copied().collect()
    } else {
        vec![node]
    };
    let label = if nodes.len() == 1 {
        files
            .name(node)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        format!("{} items", nodes.len())
    };
    super::navigation::DraggedItems { nodes, label }
}

/// One tree row. Hovering it shows the full path, logical size, allocated size and the
/// modification time.
fn tree_cells(files: &FileTree, id: NodeId, geom: RowGeom, interaction: RowInteraction) -> Div {
    let RowGeom { on_disk: _, p, .. } = geom;
    let row = tree_cell_row(files, id, geom);
    let Some(entry) = files.node(id) else {
        return row;
    };
    let RowInteraction { handle, drag } = interaction;
    let is_dir = entry.kind() == EntryKind::Directory;
    let drop_handle = handle.clone();

    let menu_handle = handle.clone();
    let mut wrapper = div()
        .id(("tree-row", id.index()))
        .debug_selector(move || format!("tree-row-{}", id.index()))
        .w_full()
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
            let at = event.position;
            menu_handle.update(cx, |shell, cx| shell.open_menu(id, at, cx));
            cx.stop_propagation();
        });
    // Drag a row onto a folder row: Move (Ctrl: Copy) opens with that folder filled in.
    if id != NodeId::ROOT {
        wrapper = wrapper.on_drag(drag, |items, _, _, cx| {
            cx.new(|_| super::navigation::DragCard(items.label.clone()))
        });
    }
    if is_dir {
        wrapper = wrapper
            .drag_over::<super::navigation::DraggedItems>(move |style, _, _, _| {
                style.bg(p.focus.opacity(0.2))
            })
            .on_drop(move |items: &super::navigation::DraggedItems, window, cx| {
                let copy = window.modifiers().secondary(cx);
                drop_handle.update(cx, |shell, cx| shell.drop_on_folder(items, id, copy, cx));
            });
    }
    let move_handle = handle.clone();
    let leave_handle = handle.clone();
    wrapper = wrapper
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
            move_handle.update(cx, |shell, cx| shell.hover_node(id, event.position, cx));
        })
        .on_hover(move |hovered: &bool, _, cx| {
            if !*hovered {
                leave_handle.update(cx, |shell, cx| shell.leave_node(cx));
            }
        });
    div().w_full().child(wrapper.child(row))
}

/// One tree row's cells, aligned under the header.
fn tree_cell_row(files: &FileTree, id: NodeId, geom: RowGeom) -> Div {
    let Some(entry) = files.node(id) else {
        return div().child("Unknown item");
    };
    let RowGeom {
        icon,
        on_disk,
        depth,
        p,
        fit,
        handle,
    } = geom;
    let bytes = explore::bytes_of(files, id, Basis::Logical);
    let share = entry.parent().and_then(|parent| {
        let whole = explore::bytes_of(files, parent, Basis::Logical);
        (whole > 0).then_some(bytes as f64 * 100.0 / whole as f64)
    });
    let share_text = share.map_or_else(|| "—".to_string(), |s| format!("{s:.1}%"));
    let items = (entry.kind() == EntryKind::Directory).then(|| {
        let totals = entry.totals();
        format_count(totals.files + totals.directories)
    });
    let on_disk_text = if on_disk {
        format_bytes(explore::bytes_of(files, id, Basis::Allocated))
    } else {
        "—".to_string()
    };
    let modified_text = entry
        .metadata()
        .modified_unix_secs
        .map_or_else(|| "—".to_string(), tree_model::format_modified);
    let ext = extension_of(files.name(id).unwrap_or_default());
    let extension_text = if entry.kind() == EntryKind::File && !ext.is_empty() {
        format!(".{ext}")
    } else {
        "—".to_string()
    };
    let name = files
        .name(id)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // Hidden entries stay readable but recede into darker gray, so they stand apart from the
    // rows the Hidden setting normally shows.
    let hidden = tree_model::is_hidden(files, id);
    let muted = if hidden {
        p.muted_foreground.opacity(0.72)
    } else {
        p.muted_foreground
    };
    let row = line(
        div()
            .h_flex()
            .gap_2()
            .items_center()
            .pl(px(INDENT_PX * depth as f32))
            .child(icon)
            .child(div().min_w_0().truncate().child(name)),
        [
            div().text_color(muted).child(share_text),
            div().child(format_bytes(bytes)),
            div().text_color(muted).child(on_disk_text),
            div().text_color(muted).child(items.unwrap_or_default()),
            div().text_color(muted).child(modified_text),
            div().text_color(muted).child(extension_text),
        ],
        fit,
        &handle,
        p,
        false,
    )
    .text_sm();
    if hidden {
        row.text_color(p.muted_foreground)
    } else {
        row
    }
}

#[cfg(test)]
#[path = "files_tree_tests.rs"]
mod tests;
