use std::path::PathBuf;

use gpui_kit::{
    AppContext, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, div, px,
};
use timberstat_core::config::AppConfig;

use super::panel;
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
                scan: ScanSettings::default(),
                key_focus: cx.focus_handle(),
                saved_searches: Vec::new(),
                search_history: Vec::new(),
                bookmarks: Vec::new(),
                recent_locations: Vec::new(),
                reduced_motion: config.reduced_motion,
                color_mode: config.color_mode,
                shortcuts: config.shortcuts.clone(),
                tree_column_widths: config.tree_column_widths.clone(),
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
            .child(panel(self.shell.read(cx), p, self.shell.clone()))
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
    let panel = view.debug_bounds("shortcut-panel").expect("panel bounds");
    let change = view
        .debug_bounds("shortcut-change-0")
        .expect("change button bounds");
    assert!(change.size.width > px(0.0) && change.size.height > px(0.0));
    assert!(
        change.origin.x >= panel.origin.x && change.right() <= panel.right(),
        "Change is clipped: {change:?} outside {panel:?}"
    );
}
