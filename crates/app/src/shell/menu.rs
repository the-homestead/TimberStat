//! The right-click menu over a tile, arc or row. It is gpui-kit's `PopupMenu`: hover and
//! keyboard highlight, Escape and click-outside dismissal come from the component. This file
//! builds its items for the clicked node and places it where the pointer was.

use gpui_kit::base::POPUP_PRIORITY;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;
use timberstat_fileops::DeleteMode;
use timberstat_filesystem::{EntryKind, NodeId};

use super::{MenuTarget, Shell, fileops_ui::TransferKindUi, tree_columns, widgets::*};
use crate::platform;

/// Builds the popup for a menu that was just opened. Runs in render, which has the window the
/// popup needs. Does nothing when no menu is open or its popup already exists.
pub(super) fn ensure_popup(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let Some(menu) = shell.menu.as_ref() else {
        return;
    };
    if menu.popup.is_some() {
        return;
    }
    let popup = match menu.target {
        MenuTarget::Node(node) => {
            if shell
                .tree
                .as_deref()
                .and_then(|files| files.node(node))
                .is_none()
            {
                return;
            }
            node_popup(shell, node, window, cx)
        }
        MenuTarget::TreeColumns => columns_popup(shell, window, cx),
    };
    // Escape, a click outside or a chosen item dismisses the popup; the menu closes with it.
    cx.subscribe(&popup, |shell, _, _: &DismissEvent, cx| {
        shell.close_menu(cx)
    })
    .detach();
    // Focused, so the arrow keys move the highlight and Enter picks.
    popup.focus_handle(cx).focus(window, cx);
    if let Some(menu) = shell.menu.as_mut() {
        menu.popup = Some(popup);
    }
}

/// What a menu item does to the node that was right-clicked.
type Run = fn(&mut Shell, NodeId, &mut Context<Shell>);

/// One row of the node menu, kept apart from the widget so the layout can be checked.
#[derive(Clone)]
pub(super) enum Entry {
    Item(String, Run),
    Menu(&'static str, Vec<Entry>),
    Separator,
}

fn item(label: impl Into<String>, run: Run) -> Entry {
    Entry::Item(label.into(), run)
}

/// The folder a node stands for: itself, or the folder that holds a file.
fn folder_of(shell: &Shell, node: NodeId) -> NodeId {
    let Some(entry) = shell.tree.as_deref().and_then(|files| files.node(node)) else {
        return node;
    };
    match entry.kind() {
        EntryKind::Directory => node,
        _ => entry.parent().unwrap_or(node),
    }
}

/// Puts the groups one after another with a separator between those that have anything.
fn joined(groups: Vec<Vec<Entry>>) -> Vec<Entry> {
    let mut out = Vec::new();
    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !out.is_empty() {
            out.push(Entry::Separator);
        }
        out.extend(group);
    }
    out
}

/// The rows of the right-click menu for a tile, arc or row: everyday actions on top, the rest
/// in submenus. Over several marked items only what applies to all of them is listed.
pub(super) fn node_entries(shell: &Shell, node: NodeId) -> Vec<Entry> {
    let Some(entry) = shell.tree.as_deref().and_then(|files| files.node(node)) else {
        return Vec::new();
    };
    let is_dir = entry.kind() == EntryKind::Directory;
    // An imported snapshot's paths are not a live read of the disk: no reveal, no file operations.
    let live = !shell.scan_io.imported;
    let changeable = live && node != NodeId::ROOT;
    // Several marked items, this one among them: the file operations act on all of them.
    let targets = shell.targets_for(node).len();
    let many = targets > 1;
    let suffix = if many {
        format!(" ({targets} items)")
    } else {
        String::new()
    };

    let mut open = Vec::new();
    if !many {
        if !is_dir && changeable {
            open.push(item("Open", |s, n, cx| s.open_file_node(n, cx)));
            if crate::open::OPEN_WITH_SUPPORTED {
                open.push(item("Open with…", |s, n, cx| s.open_with_node(n, cx)));
            }
        }
        open.push(item("Open folder", |s, n, cx| {
            let folder = folder_of(s, n);
            s.close_menu(cx);
            s.focus_on(folder, cx);
        }));
        if live {
            open.push(item(platform::REVEAL_LABEL, |s, n, cx| {
                s.show_in_explorer(n, cx)
            }));
            if is_dir {
                open.push(item("Rescan folder", |s, n, cx| s.rescan_folder(n, cx)));
            }
        }
    }

    let mut edit = Vec::new();
    if changeable {
        if !many {
            edit.push(item("Cut", |s, n, cx| s.cut_node(n, cx)));
            if let (true, Some(cut)) = (is_dir, shell.cut_name()) {
                edit.push(item(format!("Paste \"{cut}\" here (move)"), |s, n, cx| {
                    s.paste_into(n, cx)
                }));
            }
        }
        edit.push(item(format!("Copy to…{suffix}"), |s, n, cx| {
            s.begin_transfer(n, TransferKindUi::Copy, cx)
        }));
        edit.push(item(format!("Move to…{suffix}"), |s, n, cx| {
            s.begin_transfer(n, TransferKindUi::Move, cx)
        }));
        if !many {
            edit.push(item("Rename…", |s, n, cx| s.begin_rename(n, cx)));
            edit.push(item("Duplicate", |s, n, cx| s.duplicate_node(n, cx)));
        }
    }

    let mut more = Vec::new();
    if !many && is_dir && changeable {
        more.push(Entry::Menu(
            "New",
            vec![
                item("Folder", |s, n, cx| s.new_entry(n, true, cx)),
                item("File", |s, n, cx| s.new_entry(n, false, cx)),
            ],
        ));
    }
    if !many {
        let mut text = vec![item("Path", |s, n, cx| s.copy_path(n, cx))];
        if changeable {
            text.push(item("Relative path", |s, n, cx| {
                s.copy_relative_path(n, cx)
            }));
        }
        text.push(item("Name", |s, n, cx| s.copy_name(n, cx)));
        text.push(item("Metadata", |s, n, cx| s.copy_metadata(n, cx)));
        more.push(Entry::Menu("Copy as text", text));
    }
    if !many && live {
        let mut archive = Vec::new();
        if !is_dir && shell.node_is_archive(node) {
            archive.push(item("Open in archive browser", |s, n, cx| {
                s.browse_archive_node(n, cx)
            }));
            archive.push(item("Extract here", |s, n, cx| s.extract_node(n, true, cx)));
            archive.push(item("Extract to…", |s, n, cx| {
                s.extract_node(n, false, cx)
            }));
        }
        if node != NodeId::ROOT {
            archive.push(item("Add to new archive…", |s, n, cx| {
                s.add_to_new_archive(n, cx)
            }));
            archive.push(item("Add to existing archive…", |s, n, cx| {
                s.add_to_existing_archive(n, cx)
            }));
        }
        if is_dir {
            archive.push(item("Create checksum manifest…", |s, n, cx| {
                s.create_manifest(n, timberstat_hashing::Algorithm::Sha256, cx)
            }));
        }
        if !archive.is_empty() {
            more.push(Entry::Menu("Archive", archive));
        }
    }
    if live {
        let mut select = vec![
            item("Mark all in this folder", |s, n, cx| {
                let folder = folder_of(s, n);
                s.mark_all_in(folder, cx)
            }),
            item("Invert marks in this folder", |s, n, cx| {
                let folder = folder_of(s, n);
                s.invert_marks_in(folder, cx)
            }),
        ];
        let marked = shell.nav.marked.len();
        if marked > 0 {
            select.push(item(format!("Clear marks ({marked})"), |s, _, cx| {
                s.clear_marks(cx)
            }));
        }
        more.push(Entry::Menu("Select", select));
    }
    let bookmarked = shell
        .path_of_node(node)
        .is_some_and(|path| shell.nav.bookmarks.contains(&path));
    if !many && is_dir && live && !bookmarked {
        more.push(item("Bookmark folder", |s, n, cx| s.bookmark_node(n, cx)));
    }

    let mut delete = Vec::new();
    if changeable {
        delete.push(item(
            format!("Delete ({}){suffix}", platform::TRASH_NAME),
            |s, n, cx| s.begin_delete(n, DeleteMode::RecycleBin, cx),
        ));
        delete.push(item(format!("Delete permanently{suffix}"), |s, n, cx| {
            s.begin_delete(n, DeleteMode::Permanent, cx)
        }));
    }

    let mut properties = Vec::new();
    if !many && live {
        properties.push(item("Properties…", |s, n, cx| s.open_properties(n, cx)));
    }

    joined(vec![open, edit, more, delete, properties])
}

/// Adds `entries` to `popup`, building a submenu for each nested list.
fn fill_popup(
    mut popup: PopupMenu,
    entries: &[Entry],
    shell: &WeakEntity<Shell>,
    node: NodeId,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    for entry in entries {
        popup = match entry {
            Entry::Separator => popup.separator(),
            Entry::Item(label, run) => {
                let (shell, run) = (shell.clone(), *run);
                popup.item(PopupMenuItem::new(label.clone()).on_click(
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = shell.update(cx, |shell, cx| run(shell, node, cx));
                    },
                ))
            }
            Entry::Menu(label, entries) => {
                let (shell, entries) = (shell.clone(), entries.clone());
                popup.submenu(*label, window, cx, move |menu, window, cx| {
                    fill_popup(menu, &entries, &shell, node, window, cx)
                })
            }
        };
    }
    popup
}

/// Builds the right-click menu for a tile, arc or row, headed by what it acts on.
fn node_popup(
    shell: &Shell,
    node: NodeId,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<PopupMenu> {
    let targets = shell.targets_for(node).len();
    let title = if targets > 1 {
        format!("{targets} items")
    } else {
        shell
            .tree
            .as_deref()
            .and_then(|files| files.name(node))
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let entries = node_entries(shell, node);
    let shell_ref = cx.entity().downgrade();
    PopupMenu::build(window, cx, move |popup, window, cx| {
        let popup = popup.min_w(px(220.)).label(title).separator();
        fill_popup(popup, &entries, &shell_ref, node, window, cx)
    })
}

/// Builds the Files tree header menu: one checkable item per data column.
fn columns_popup(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> Entity<PopupMenu> {
    let visibility = shell.tree_columns.visibility();
    let shell_ref = cx.entity().downgrade();
    PopupMenu::build(window, cx, move |mut popup, _, _| {
        popup = popup.min_w(px(200.)).label("Columns").separator();
        for (column, shown) in visibility.iter().enumerate() {
            let shell_ref = shell_ref.clone();
            popup = popup.item(
                PopupMenuItem::new(tree_columns::title(column))
                    .checked(*shown)
                    .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = shell_ref.update(cx, |shell, cx| {
                            shell.tree_column_toggle(column, cx);
                        });
                    }),
            );
        }
        popup
    })
}

/// The open menu's popup, placed at the pointer, over a full-window layer that closes it on
/// any click outside.
pub(super) fn menu_overlay(shell: &Shell, _p: Palette, handle: Entity<Shell>) -> Option<Div> {
    let menu = shell.menu.as_ref()?;
    let popup = menu.popup.clone()?;
    let close = handle;
    Some(
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .on_mouse_down(MouseButton::Left, {
                let close = close.clone();
                move |_, _, cx| close.update(cx, |shell, cx| shell.close_menu(cx))
            })
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                close.update(cx, |shell, cx| shell.close_menu(cx))
            })
            .child(
                deferred(
                    anchored()
                        .position(menu.at)
                        .offset(point(px(14.), px(14.)))
                        .child(
                            div()
                                .id("context-menu")
                                .debug_selector(|| "context-menu".into())
                                // Clicks on the popup must not reach the layer, or it would close first.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                                .child(popup),
                        ),
                )
                .with_priority(POPUP_PRIORITY),
            ),
    )
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
