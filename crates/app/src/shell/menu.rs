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
            let Some(entry) = shell.tree.as_deref().and_then(|files| files.node(node)) else {
                return;
            };
            let is_dir = entry.kind() == EntryKind::Directory;
            // A folder opens itself. A file opens the folder that holds it.
            let open_target = if is_dir { Some(node) } else { entry.parent() };
            node_popup(shell, node, is_dir, open_target, window, cx)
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

/// Builds the right-click menu for a tile, arc or row.
fn node_popup(
    shell: &Shell,
    node: NodeId,
    is_dir: bool,
    open_target: Option<NodeId>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Entity<PopupMenu> {
    let name = shell
        .tree
        .as_deref()
        .and_then(|files| files.name(node))
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // An imported snapshot's paths are not a live read of the disk: no reveal, no file operations.
    let imported = shell.scan_io.imported;
    let paste_label = match (is_dir, shell.cut_name()) {
        (true, Some(cut)) => Some(format!("Paste \"{cut}\" here (move)")),
        _ => None,
    };
    let is_archive = !is_dir && shell.node_is_archive(node);
    // Several marked items, this one among them: the file operations act on all of them.
    let many = shell.targets_for(node).len();
    let marked_count = shell.nav.marked.len();
    let suffix = if many > 1 {
        format!(" ({many} items)")
    } else {
        String::new()
    };
    let bookmarked = is_dir
        && shell
            .path_of_node(node)
            .is_some_and(|path| shell.nav.bookmarks.contains(&path));
    let shell_ref = cx.entity().downgrade();

    let popup = PopupMenu::build(window, cx, move |mut popup, _, _| {
        let act = |f: fn(&mut Shell, NodeId, &mut Context<Shell>)| {
            let shell_ref = shell_ref.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = shell_ref.update(cx, |shell, cx| f(shell, node, cx));
            }
        };
        popup = popup.min_w(px(220.)).label(name).separator();
        if let Some(target) = open_target {
            let shell_ref = shell_ref.clone();
            popup = popup.item(PopupMenuItem::new("Open folder").on_click(move |_, _, cx| {
                let _ = shell_ref.update(cx, |shell, cx| {
                    shell.close_menu(cx);
                    shell.focus_on(target, cx);
                });
            }));
        }
        popup = popup
            .item(PopupMenuItem::new("Copy path").on_click(act(|s, n, cx| s.copy_path(n, cx))));
        if !imported {
            popup = popup.item(
                PopupMenuItem::new(platform::REVEAL_LABEL)
                    .on_click(act(|s, n, cx| s.show_in_explorer(n, cx))),
            );
            if is_dir {
                popup = popup.item(
                    PopupMenuItem::new("Rescan folder")
                        .on_click(act(|s, n, cx| s.rescan_folder(n, cx))),
                );
            }
        }
        if !imported {
            popup = popup.item(
                PopupMenuItem::new("Properties…")
                    .on_click(act(|s, n, cx| s.open_properties(n, cx))),
            );
            if is_archive {
                popup = popup
                    .separator()
                    .item(
                        PopupMenuItem::new("Open in archive browser")
                            .on_click(act(|s, n, cx| s.browse_archive_node(n, cx))),
                    )
                    .item(
                        PopupMenuItem::new("Extract here")
                            .on_click(act(|s, n, cx| s.extract_node(n, true, cx))),
                    )
                    .item(
                        PopupMenuItem::new("Extract to…")
                            .on_click(act(|s, n, cx| s.extract_node(n, false, cx))),
                    );
            }
            if is_dir && !bookmarked {
                popup = popup.item(
                    PopupMenuItem::new("Bookmark folder")
                        .on_click(act(|s, n, cx| s.bookmark_node(n, cx))),
                );
            }
            popup = popup
                .item(
                    PopupMenuItem::new("Mark all in this folder")
                        .on_click(act(|s, _, cx| s.mark_all_here(cx))),
                )
                .item(
                    PopupMenuItem::new("Invert marks in this folder")
                        .on_click(act(|s, _, cx| s.invert_marks_here(cx))),
                );
            if marked_count > 0 {
                popup = popup.item(
                    PopupMenuItem::new(format!("Clear marks ({marked_count})"))
                        .on_click(act(|s, _, cx| s.clear_marks(cx))),
                );
            }
            if is_dir {
                popup = popup.item(
                    PopupMenuItem::new("Create checksum manifest…").on_click(act(|s, n, cx| {
                        s.create_manifest(n, timberstat_hashing::Algorithm::Sha256, cx)
                    })),
                );
            }
            if node != NodeId::ROOT {
                popup = popup
                    .item(
                        PopupMenuItem::new("Add to new archive…")
                            .on_click(act(|s, n, cx| s.add_to_new_archive(n, cx))),
                    )
                    .item(
                        PopupMenuItem::new("Add to existing archive…")
                            .on_click(act(|s, n, cx| s.add_to_existing_archive(n, cx))),
                    );
            }
        }
        popup = popup
            .separator()
            .item(PopupMenuItem::new("Copy name").on_click(act(|s, n, cx| s.copy_name(n, cx))))
            .item(
                PopupMenuItem::new("Copy metadata")
                    .on_click(act(|s, n, cx| s.copy_metadata(n, cx))),
            );
        if node != NodeId::ROOT && !imported {
            popup = popup.item(
                PopupMenuItem::new("Copy relative path")
                    .on_click(act(|s, n, cx| s.copy_relative_path(n, cx))),
            );
            popup = popup.separator();
            if is_dir {
                popup = popup
                    .item(
                        PopupMenuItem::new("New folder")
                            .on_click(act(|s, n, cx| s.new_entry(n, true, cx))),
                    )
                    .item(
                        PopupMenuItem::new("New file")
                            .on_click(act(|s, n, cx| s.new_entry(n, false, cx))),
                    );
            } else {
                popup = popup.item(
                    PopupMenuItem::new("Open").on_click(act(|s, n, cx| s.open_file_node(n, cx))),
                );
                if crate::open::OPEN_WITH_SUPPORTED {
                    popup = popup.item(
                        PopupMenuItem::new("Open with…")
                            .on_click(act(|s, n, cx| s.open_with_node(n, cx))),
                    );
                }
            }
            popup = popup
                .item(
                    PopupMenuItem::new("Duplicate")
                        .on_click(act(|s, n, cx| s.duplicate_node(n, cx))),
                )
                .item(PopupMenuItem::new("Cut").on_click(act(|s, n, cx| s.cut_node(n, cx))));
            if let Some(label) = paste_label.clone() {
                popup = popup
                    .item(PopupMenuItem::new(label).on_click(act(|s, n, cx| s.paste_into(n, cx))));
            }
        }
        if node != NodeId::ROOT && !imported {
            popup = popup
                .separator()
                .item(
                    PopupMenuItem::new(format!("Copy to…{suffix}")).on_click(act(|s, n, cx| {
                        s.begin_transfer(n, TransferKindUi::Copy, cx)
                    })),
                )
                .item(
                    PopupMenuItem::new(format!("Move to…{suffix}")).on_click(act(|s, n, cx| {
                        s.begin_transfer(n, TransferKindUi::Move, cx)
                    })),
                )
                .item(PopupMenuItem::new("Rename…").on_click(act(|s, n, cx| s.begin_rename(n, cx))))
                .separator()
                .item(
                    PopupMenuItem::new(format!("Delete ({}){suffix}", platform::TRASH_NAME))
                        .on_click(act(|s, n, cx| {
                            s.begin_delete(n, DeleteMode::RecycleBin, cx)
                        })),
                )
                .item(
                    PopupMenuItem::new(format!("Delete permanently{suffix}"))
                        .on_click(act(|s, n, cx| s.begin_delete(n, DeleteMode::Permanent, cx))),
                );
        }
        popup
    });
    popup
}

/// Builds the Files tree header menu: one checkable item per data column.
fn columns_popup(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> Entity<PopupMenu> {
    let visibility = shell.tree_columns.visibility();
    let shell_ref = cx.entity().downgrade();
    PopupMenu::build(window, cx, move |mut popup, _, _| {
        popup = popup.min_w(px(200.)).label("Columns").separator();
        for column in 0..tree_columns::COLUMNS {
            let shell_ref = shell_ref.clone();
            popup = popup.item(
                PopupMenuItem::new(tree_columns::title(column))
                    .checked(visibility[column])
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
