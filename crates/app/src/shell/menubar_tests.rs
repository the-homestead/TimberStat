use std::path::PathBuf;

use gpui_kit::{AppContext, Entity, OwnedMenu, OwnedMenuItem, TestAppContext};
use timberstat_core::config::AppConfig;
use timberstat_core::workspace::WidgetKind;

use super::menus;
use crate::shell::{ChartConfig, ScanSettings, Shell, ShellStart};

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

fn view_menu(cx: &mut TestAppContext, shell: &Entity<Shell>) -> OwnedMenu {
    cx.read(|cx| menus(shell.read(cx), false))
        .into_iter()
        .find(|menu| menu.name == "View")
        .expect("View menu")
}

fn action_names(menu: &OwnedMenu) -> Vec<&str> {
    menu.items
        .iter()
        .filter_map(|item| match item {
            OwnedMenuItem::Action { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

fn submenu<'a>(menu: &'a OwnedMenu, name: &str) -> &'a OwnedMenu {
    menu.items
        .iter()
        .find_map(|item| match item {
            OwnedMenuItem::Submenu(menu) if menu.name == name => Some(menu),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {name} submenu"))
}

#[gpui_kit::test]
fn view_menu_groups_navigation_workspaces_and_widgets(cx: &mut TestAppContext) {
    let shell = shell(cx);
    let view = view_menu(cx, &shell);
    assert_eq!(
        action_names(&view),
        [
            "Back",
            "Forward",
            "Places…",
            "Undo layout",
            "Reset layout",
            "Manage workspaces…",
            "Dark theme"
        ]
    );
    let submenus: Vec<&str> = view
        .items
        .iter()
        .filter_map(|item| match item {
            OwnedMenuItem::Submenu(menu) => Some(menu.name.as_ref()),
            _ => None,
        })
        .collect();
    assert_eq!(submenus, ["Workspaces", "Widgets"]);
}

#[gpui_kit::test]
fn widget_menu_uses_titles_and_category_labels(cx: &mut TestAppContext) {
    let shell = shell(cx);
    let view = view_menu(cx, &shell);
    let widgets = submenu(&view, "Widgets");
    let labels: Vec<&str> = widgets
        .items
        .iter()
        .filter_map(|item| match item {
            OwnedMenuItem::Action {
                name,
                disabled: true,
                ..
            } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Files", "Data", "Charts", "Insights"]);

    let mut actual: Vec<String> = widgets
        .items
        .iter()
        .filter_map(|item| match item {
            OwnedMenuItem::Action {
                name,
                disabled: false,
                ..
            } => Some(name.clone()),
            _ => None,
        })
        // The trailing "Add Widget" command is not a widget of its own.
        .filter(|name| name != "Add Widget")
        .collect();
    let mut expected: Vec<String> = WidgetKind::ALL
        .into_iter()
        .map(|kind| kind.title().to_string())
        .collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

#[gpui_kit::test]
fn help_menu_offers_the_tour_changelog_and_about(cx: &mut TestAppContext) {
    let shell = shell(cx);
    let help = cx
        .read(|cx| menus(shell.read(cx), false))
        .into_iter()
        .find(|menu| menu.name == "Help")
        .expect("Help menu");
    assert_eq!(
        action_names(&help),
        [
            "Take the tour",
            "Changelog…",
            "Open log folder",
            "About TimberStat…"
        ]
    );
}
