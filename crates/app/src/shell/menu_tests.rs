use std::path::PathBuf;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{TestAppContext, point, px};
use timberstat_core::config::AppConfig;

use crate::shell::{ChartConfig, ContextMenu, MenuTarget, ScanSettings, Shell, ShellStart};

#[gpui_kit::test]
fn context_menu_stays_inside_the_window(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let config = AppConfig::default();
    let (shell, view) = cx.add_window_view(|_, cx| {
        Shell::new(
            Vec::new(),
            PathBuf::new(),
            config.workspace.clone().unwrap_or_default(),
            config.ui_scale,
            config.drive_modes.clone(),
            ChartConfig {
                sunburst_rings: config.sunburst_rings,
                treemap_depth: config.treemap_depth,
                relayout: config.relayout,
            },
            ShellStart {
                treemap_colors: Default::default(),
                scan: ScanSettings::default(),
                key_focus: cx.focus_handle(),
                saved_searches: Vec::new(),
                search_history: Vec::new(),
                bookmarks: Vec::new(),
                recent_locations: Vec::new(),
                reduced_motion: config.reduced_motion,
                debug_logging: config.debug_logging,
                color_mode: config.color_mode,
                treemap_legend: config.treemap_legend,
                delete_card_corner: config.delete_card_corner,
                shortcuts: config.shortcuts.clone(),
                tree_column_widths: config.tree_column_widths.clone(),
                tree_column_visibility: config.tree_column_visibility.clone(),
                keep_last_scan: false,
            },
        )
    });
    view.update(|window, cx| {
        let popup = PopupMenu::build(window, cx, |popup, _, _| {
            popup.item(PopupMenuItem::new("Copy path"))
        });
        shell.update(cx, |shell, cx| {
            shell.menu = Some(ContextMenu {
                target: MenuTarget::Node(timberstat_filesystem::NodeId::ROOT),
                at: point(px(10_000.), px(10_000.)),
                popup: Some(popup),
            });
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    let viewport = view.update(|window, _| window.viewport_size());
    let bounds = view.debug_bounds("context-menu").expect("menu bounds");
    assert!(
        bounds.origin.x >= px(0.0)
            && bounds.origin.y >= px(0.0)
            && bounds.right() <= viewport.width
            && bounds.bottom() <= viewport.height,
        "context menu escaped the window: {bounds:?}, viewport {viewport:?}"
    );
}

use super::{Entry, node_entries};
use crate::shell::render_tests::{load, new_shell, node, open, settle};
use timberstat_filesystem::NodeId;

/// The labels of one menu level; separators are `-` and submenus end in `>`.
fn labels(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Item(label, _) => label.clone(),
            Entry::Menu(label, _) => format!("{label} >"),
            Entry::Separator => "-".to_string(),
        })
        .collect()
}

fn submenu<'a>(entries: &'a [Entry], name: &str) -> &'a [Entry] {
    entries
        .iter()
        .find_map(|entry| match entry {
            Entry::Menu(label, items) if *label == name => Some(items.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no submenu {name}"))
}

#[gpui_kit::test]
fn a_folder_menu_groups_the_less_used_actions(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let _tmp = load(cx, &shell);
    let code = node(&shell, cx, "code");
    let entries = cx.read(|cx| node_entries(shell.read(cx), code));

    assert_eq!(
        labels(&entries),
        [
            "Open folder",
            crate::platform::REVEAL_LABEL,
            "Rescan folder",
            "-",
            "Cut",
            "Copy to…",
            "Move to…",
            "Rename…",
            "Duplicate",
            "-",
            "New >",
            "Copy as text >",
            "Archive >",
            "Select >",
            "Bookmark folder",
            "-",
            &format!("Delete ({})", crate::platform::TRASH_NAME),
            "Delete permanently",
            "-",
            "Properties…",
        ]
    );
    assert_eq!(
        labels(submenu(&entries, "Copy as text")),
        ["Path", "Relative path", "Name", "Metadata"]
    );
}

#[gpui_kit::test]
fn a_menu_over_marked_items_offers_only_what_applies_to_all(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let _tmp = load(cx, &shell);
    let code = node(&shell, cx, "code");
    let docs = node(&shell, cx, "docs");
    shell.update(cx, |shell, _| {
        shell.nav.marked = [code, docs].into_iter().collect();
    });
    let entries = cx.read(|cx| node_entries(shell.read(cx), code));

    assert_eq!(
        labels(&entries),
        [
            "Copy to… (2 items)",
            "Move to… (2 items)",
            "-",
            "Select >",
            "-",
            &format!("Delete ({}) (2 items)", crate::platform::TRASH_NAME),
            "Delete permanently (2 items)",
        ]
    );
}

#[gpui_kit::test]
fn the_keyboard_marks_inside_the_folder_that_was_right_clicked(cx: &mut TestAppContext) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    let _tmp = load(cx, &shell);
    let code = node(&shell, cx, "code");
    settle(cx, window);
    shell.update(cx, |shell, cx| {
        shell.open_menu(code, point(px(200.), px(200.)), cx);
    });
    settle(cx, window);

    // Up from nothing starts at the bottom: Properties, the two deletes, Bookmark, Select.
    let mut view = gpui_kit::VisualTestContext::from_window(window, cx);
    view.simulate_keystrokes("up up up up up right enter");
    settle(cx, window);

    let (marked, inside, open_menu) = cx.read(|cx| {
        let shell = shell.read(cx);
        let files = shell.tree.as_deref().unwrap();
        let mut inside: Vec<NodeId> = files.children(code).collect();
        inside.sort();
        (
            shell.nav.marked.iter().copied().collect::<Vec<_>>(),
            inside,
            shell.menu.is_some(),
        )
    });
    assert_eq!(marked, inside);
    assert!(!open_menu, "the whole menu closed");
}
