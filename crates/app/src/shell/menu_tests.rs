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
