use std::path::PathBuf;

use gpui_kit::{
    AppContext, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, div, px,
};
use timberstat_core::config::AppConfig;

use super::{GROUPS, group_panel, keys_words};
use crate::shell::keymap::commands;
use crate::shell::widgets::Palette;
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

struct Root {
    shell: Entity<Shell>,
}

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        let p = Palette::from_app(cx);
        div()
            .w(px(360.0))
            .child(group_panel(self.shell.read(cx), p, self.shell.clone(), 0))
    }
}

#[gpui_kit::test]
fn shortcut_controls_fit_the_settings_field(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let shell = shell(cx);
    let (_, view) = cx.add_window_view(|_, _| Root {
        shell: shell.clone(),
    });
    view.update(|window, cx| window.draw(cx).clear(cx));
    let panel = view.debug_bounds("shortcut-group-0").expect("group bounds");
    let change = view
        .debug_bounds("shortcut-change-0")
        .expect("change button bounds");
    assert!(change.size.width > px(0.0) && change.size.height > px(0.0));
    assert!(
        change.origin.x >= panel.origin.x && change.right() <= panel.right(),
        "Change is clipped: {change:?} outside {panel:?}"
    );
}

#[test]
fn every_command_is_in_exactly_one_group() {
    for command in commands() {
        let homes = GROUPS
            .iter()
            .filter(|(_, ids)| ids.contains(&command.id))
            .count();
        assert_eq!(homes, 1, "{} is in {homes} groups", command.id);
    }
    let known: Vec<&str> = commands().iter().map(|command| command.id).collect();
    for (title, ids) in GROUPS {
        for id in ids {
            assert!(known.contains(id), "{title} lists unknown command {id}");
        }
    }
}

#[test]
fn keys_read_as_words() {
    assert_eq!(keys_words("ctrl-shift-p"), "Ctrl+Shift+P");
    assert_eq!(keys_words("alt-left"), "Alt+Left arrow");
    assert_eq!(keys_words("ctrl--"), "Ctrl+-");
    assert_eq!(keys_words("?"), "?");
    assert_eq!(keys_words("backspace"), "Backspace");
    assert_eq!(keys_words("ctrl-k ctrl-s"), "Ctrl+K, then Ctrl+S");
    assert_eq!(keys_words("  "), "no key");
}
