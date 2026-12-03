use std::path::PathBuf;

use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, InputEvent, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, Styled, TestAppContext, Window,
    WindowBounds, WindowOptions, div, point, px, size,
};
use timberstat_core::config::AppConfig;

use super::{line, sort_header};
use crate::shell::widget_bodies::SCROLL_GUTTER_PX;
use crate::shell::widgets::Palette;
use crate::shell::{ChartConfig, ScanSettings, Shell, ShellStart};
use crate::tree_model::{Column, Sort};

struct Header {
    shell: Entity<Shell>,
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let widths = self.shell.read(cx).tree_column_widths();
        let sort = Sort::default();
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
                &widths,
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
                color_mode: config.color_mode,
                shortcuts: config.shortcuts.clone(),
                tree_column_widths: config.tree_column_widths.clone(),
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
    let before = cx.read(|cx| shell.read(cx).tree_column_widths());
    cx.update_window(window, |_, window, cx| {
        frame(window, cx);
        // The name cell flexes. The first divider begins after the right padding and the
        // fixed-width block of six cells plus their six 8px dividers are subtracted.
        let fixed_columns = before.iter().sum::<f32>() + 8.0 * before.len() as f32;
        let first_divider =
            px(1000.0) - px(super::LINE_INSET + SCROLL_GUTTER_PX) - px(fixed_columns);
        let start = point(first_divider + px(4.0), px(super::TREE_HEADER_PX / 2.0));
        let sort_point = point(start.x + px(4.0 + before[0] / 2.0), start.y);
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

    let after = cx.read(|cx| shell.read(cx).tree_column_widths()[0]);
    assert_eq!(
        after,
        before[0] + 50.0,
        "header drag produced the wrong width: {} -> {after}",
        before[0]
    );
}
