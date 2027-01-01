use std::path::PathBuf;

use gpui_kit::{AppContext, Entity, TestAppContext};
use timberstat_core::config::AppConfig;
use timberstat_core::workspace::WidgetKind;

use crate::shell::{ChartConfig, ScanSettings, Shell, ShellStart};

use super::{Grip, WidgetDrag};

fn shell(cx: &mut TestAppContext) -> Entity<Shell> {
    cx.new(|cx| {
        let config = AppConfig::default();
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
    })
}

fn unique_kinds(shell: &Shell) -> Vec<WidgetKind> {
    let mut kinds: Vec<WidgetKind> = shell.layout.widgets.iter().map(|p| p.kind).collect();
    kinds.sort_by_key(|kind| kind.name());
    let mut unique = kinds.clone();
    unique.dedup();
    assert_eq!(kinds, unique, "the layout holds a widget twice");
    kinds
}

#[gpui_kit::test]
fn a_press_that_never_moves_shows_no_preview(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, _| {
        shell.begin_widget_drag(WidgetKind::Pie, gpui::point(gpui::px(100.), gpui::px(100.)));
        assert!(!shell.drag_moved, "a press alone is not a drag");
        assert!(shell.drag_preview_visible().is_none());
    });
}

#[gpui_kit::test]
fn a_drag_that_ends_clears_the_preview(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, _| {
        shell.begin_widget_drag(WidgetKind::Pie, gpui::point(gpui::px(100.), gpui::px(100.)));
        shell.drag_moved = true;
        assert!(shell.drag_preview_visible().is_some());
    });
    // The release can land anywhere; the drag state must not survive it.
    shell.update(cx, |shell, cx| shell.finish_widget_drag(cx));
    shell.update(cx, |shell, _| {
        assert!(!shell.drag_moved);
        assert!(shell.drag_kind.is_none());
        assert!(shell.drag_target.is_none());
        assert!(shell.drag_preview_visible().is_none());
    });
}

#[gpui_kit::test]
fn dropping_a_widget_never_duplicates_it(cx: &mut TestAppContext) {
    let shell = shell(cx);
    shell.update(cx, |shell, _| {
        let before = unique_kinds(shell);
        let target = shell.layout.frame(WidgetKind::Summary).expect("summary");
        let drag = WidgetDrag {
            kind: WidgetKind::Pie,
            grip: Grip::Move,
        };
        // Drop the pie on the left of the summary.
        let x = target.x + target.w / 8.0;
        let y = target.y + target.h / 2.0;
        let next = timberstat_core::layout_resize::place_widget(&shell.layout, drag.kind, x, y);
        shell.layout = next;
        let after = unique_kinds(shell);
        assert_eq!(before, after);
    });
}
