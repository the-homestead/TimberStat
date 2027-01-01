use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;

use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, InputEvent, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, Styled, TestAppContext, Window,
    WindowBounds, WindowOptions, div, point, px, size,
};
use timberstat_core::config::AppConfig;
use timberstat_filesystem::{EntryKind, FileTree, Metadata, NewEntry, NodeId};

use super::{TreeView, line, sort_header, tree_items};
use crate::search::Query;
use crate::shell::tree_columns::{DIVIDER, Fit};
use crate::shell::widgets::Palette;
use crate::shell::{ChartConfig, ScanSettings, Shell, ShellStart};
use crate::tree_model::{Column, Sort};

struct Header {
    shell: Entity<Shell>,
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sort = Sort::default();
        let fit = self.shell.read(cx).tree_columns.fit(1000.0);
        div().w(px(1000.0)).h(px(24.0)).child(
            line(
                sort_header("Folder", Column::Name, sort, &self.shell),
                [
                    sort_header("% parent", Column::Percent, sort, &self.shell),
                    sort_header("Size", Column::Size, sort, &self.shell),
                    sort_header("On-disk", Column::OnDisk, sort, &self.shell),
                    sort_header("Items", Column::Items, sort, &self.shell),
                    sort_header("Modified", Column::Modified, sort, &self.shell),
                    sort_header("Ext", Column::Extension, sort, &self.shell),
                ],
                fit,
                &self.shell,
                Palette::from_app(cx),
                true,
            )
            .h(px(24.0)),
        )
    }
}

// Native GPUI dispatch only: Kit's observation helpers enable its image-based test-support
// feature, which adds an unnecessary AVIF/libfuzzer dependency chain to this workspace.
fn frame(window: &mut Window, cx: &mut App) {
    window.refresh();
    window.draw(cx).clear(cx);
}

fn pointer_move(
    window: &mut Window,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    pressed_button: Option<MouseButton>,
    cx: &mut App,
) {
    frame(window, cx);
    window.dispatch_event(
        MouseMoveEvent {
            position,
            pressed_button,
            modifiers: window.modifiers(),
        }
        .to_platform_input(),
        cx,
    );
    frame(window, cx);
}

fn pointer_down(
    window: &mut Window,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    button: MouseButton,
    cx: &mut App,
) {
    frame(window, cx);
    window.dispatch_event(
        MouseDownEvent {
            button,
            position,
            modifiers: window.modifiers(),
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        cx,
    );
    frame(window, cx);
}

fn pointer_up(
    window: &mut Window,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    button: MouseButton,
    cx: &mut App,
) {
    frame(window, cx);
    window.dispatch_event(
        MouseUpEvent {
            button,
            position,
            modifiers: window.modifiers(),
            click_count: 1,
        }
        .to_platform_input(),
        cx,
    );
    frame(window, cx);
}

fn entry(name: &str, kind: EntryKind, logical_size: u64) -> NewEntry {
    NewEntry {
        name: OsString::from(name),
        kind,
        logical_size,
        physical_size: None,
        identity: None,
        hardlink_duplicate: false,
        unreadable: false,
        metadata: Metadata::default(),
    }
}

fn files_fixture(child_count: usize) -> (FileTree, NodeId) {
    let mut files = FileTree::with_root(NewEntry::directory(
        OsString::from("root"),
        Metadata::default(),
    ));
    let big = files
        .add_child(
            NodeId::ROOT,
            NewEntry::directory(OsString::from("big"), Metadata::default()),
        )
        .unwrap();
    for index in 0..child_count {
        files
            .add_child(
                big,
                entry(&format!("child-{index:02}.bin"), EntryKind::File, 10),
            )
            .unwrap();
    }
    files
        .add_child(NodeId::ROOT, entry(".secret", EntryKind::File, 5))
        .unwrap();
    files
        .add_child(big, entry("nested.txt", EntryKind::File, 3))
        .unwrap();
    (files, big)
}

#[test]
fn fresh_tree_is_collapsed_and_hides_dot_entries_by_default() {
    let (files, big) = files_fixture(1);
    let query = Query::new("", Some(&files));
    let expanded = HashSet::new();
    let view = TreeView {
        query: &query,
        sort: Sort::default(),
        show_hidden: false,
        expanded: &expanded,
    };
    let items = tree_items(&files, &view);
    let labels: Vec<&str> = items.iter().map(|item| item.label.as_ref()).collect();
    assert_eq!(labels, ["big"], "hidden entries are left out by default");
    let folder = items
        .iter()
        .find(|item| item.id == big.index().to_string())
        .expect("top-level folder is listed");
    assert!(!folder.is_expanded(), "top-level folders start collapsed");
    assert_eq!(folder.children.len(), 1, "a closed folder shows its toggle");
    assert!(folder.children[0].is_disabled());
}

#[test]
fn showing_hidden_lists_dot_entries_and_open_folders_have_no_row_cap() {
    let (files, big) = files_fixture(60);
    let query = Query::new("", Some(&files));
    let mut expanded = HashSet::new();
    expanded.insert(big);
    let view = TreeView {
        query: &query,
        sort: Sort::default(),
        show_hidden: true,
        expanded: &expanded,
    };
    let items = tree_items(&files, &view);
    assert!(
        items.iter().any(|item| item.label == ".secret"),
        "dot entries show when Hidden is on"
    );
    let folder = items
        .iter()
        .find(|item| item.id == big.index().to_string())
        .expect("top-level folder is listed");
    assert!(folder.is_expanded());
    assert_eq!(
        folder.children.len(),
        61,
        "every child is listed, including the 60 files past the old 40-row cap"
    );
    assert!(
        folder
            .children
            .iter()
            .all(|item| !item.label.contains("more not shown")),
        "no truncation row is added"
    );
}

#[gpui_kit::test]
fn horizontal_header_drag_changes_the_real_column_width(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let config = AppConfig::default();
    let shell = cx.new(|cx| {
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
    let view_shell = shell.clone();
    let (window, _view) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(0.0), px(0.0)),
                    size: size(px(1000.0), px(24.0)),
                })),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Header { shell: view_shell }),
        )
        .expect("open test window")
    });
    let fit = |cx: &App| -> Fit { shell.read(cx).tree_columns.fit(1000.0) };
    let before = cx.read(fit);
    cx.update_window(window, |_, window, cx| {
        frame(window, cx);
        // The Folder column ends here, and its handle fills the next 8px.
        let edge = px(DIVIDER + before.name);
        let start = point(edge + px(DIVIDER / 2.0), px(super::TREE_HEADER_PX / 2.0));
        let sort_point = point(start.x + px(4.0 + before.widths[0] / 2.0), start.y);
        pointer_down(window, sort_point, MouseButton::Left, cx);
        pointer_up(window, sort_point, MouseButton::Left, cx);
        assert_eq!(shell.read(cx).tree_sort.column, Column::Percent);

        pointer_move(window, start, None, cx);
        pointer_down(window, start, MouseButton::Left, cx);
        assert!(
            shell.read(cx).tree_columns.dragging(),
            "divider mouse-down did not arm TreeColumns at {start:?}"
        );
        // The first move creates GPUI's active drag; the second delivers DragMoveEvent.
        pointer_move(
            window,
            start + point(px(10.0), px(0.0)),
            Some(MouseButton::Left),
            cx,
        );
        assert!(cx.has_active_drag(), "GPUI drag did not start");
        // Stay in the 24px header: the old sibling-list mouse-move path never saw this gesture.
        pointer_move(
            window,
            start + point(px(50.0), px(0.0)),
            Some(MouseButton::Left),
            cx,
        );
    })
    .unwrap();

    // The Folder column grew by as much as the pointer moved, so its edge is under it.
    // Every number column stays; the ones on the right narrow instead of disappearing.
    let after = cx.read(fit);
    assert_eq!(after.name, before.name + 50.0);
    assert!(after.widths.iter().all(|width| *width > 0.0));
    assert!(after.widths[5] < before.widths[5], "Ext made room for it");
    assert!(after.widths[4] > 0.0, "Modified stays visible");
    assert_eq!(after.widths[..4], before.widths[..4]);
}
