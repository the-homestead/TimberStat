//! The Files, pie, Treemap and Sunburst views over a finished walk. Each takes the
//! scanned tree and the folder the user has focused on, and reads only from them.

use gpui_kit::component::{Disableable, button::Button, chart::PieChart, *};
use gpui_kit::*;

use timberstat_core::workspace::WidgetKind;
use timberstat_filesystem::{FileTree, NodeId};

use super::{
    Shell,
    live::{self, LiveTween},
    widgets::*,
};
use crate::{
    explore::{self, Basis},
    scan::format_bytes,
};

const PIE_SLICES: usize = 10;

/// One entry in a legend or a pie: name, size, and the node to drill into when it is a folder.
#[derive(Clone)]
pub(super) struct Item {
    pub(super) name: String,
    pub(super) bytes: u64,
    pub(super) node: Option<NodeId>,
    pub(super) color: Hsla,
}

/// The folder's share by item, as a pie chart with a clickable legend. While a walk runs, each
/// slice moves from the size it was shown at to its new size.
pub fn pie_card(
    files: &FileTree,
    focus: NodeId,
    p: Palette,
    handle: Entity<Shell>,
    basis: Basis,
    room: super::widget_bodies::Room,
    live: Option<LiveTween<'_>>,
) -> Div {
    let slices = explore::slices(files, focus, PIE_SLICES, basis);
    let shown: Vec<f32> = match live {
        Some(live) => live::pie_values(files, &slices, live)
            .into_iter()
            .map(|value| value as f32)
            .collect(),
        None => slices.iter().map(|slice| slice.bytes as f32).collect(),
    };
    let below = (room.h - PIE_HEADING_PX).max(0.0);
    let side = below.min(room.w * 0.5).max(60.0);
    let legend_rows = legend_rows(below);
    let items: Vec<Item> = slices
        .iter()
        .enumerate()
        .map(|(index, slice)| Item {
            name: slice.name.clone(),
            bytes: slice.bytes,
            node: slice.node.filter(|_| slice.is_dir),
            color: if live::is_synthetic(&slice.name) {
                p.muted_foreground
            } else {
                slot_color(index, slice.node.is_none(), p)
            },
        })
        .collect();
    let total: u64 = items.iter().map(|item| item.bytes).sum();
    let pie_data: Vec<(Item, f32)> = items.iter().cloned().zip(shown).collect();

    let chart = PieChart::new(pie_data)
        .value(|pair: &(Item, f32)| pair.1)
        .color(|pair: &(Item, f32)| pair.0.color)
        .tooltip_name(|pair: &(Item, f32)| SharedString::from(pair.0.name.clone()))
        .tooltip_value(move |pair: &(Item, f32), _, _| {
            let share = if total > 0 {
                pair.0.bytes as f64 * 100.0 / total as f64
            } else {
                0.0
            };
            SharedString::from(format!("{}  ({share:.1}%)", format_bytes(pair.0.bytes)))
        })
        .inner_radius_ratio(0.6)
        .outer_radius(side / 2.0 - 2.0);

    // The widget is the card, so the pie draws straight into its body.
    div()
        .v_flex()
        .gap_3()
        .child(section_heading("Share by item", p))
        .child(
            div()
                .h_flex()
                .gap_6()
                .items_center()
                .child(div().flex_shrink_0().w(px(side)).h(px(side)).child(chart))
                .child(legend(items, total, legend_rows, p, handle, None)),
        )
}

/// Height of the "Share by item" heading and the gap under it, in pixels.
const PIE_HEADING_PX: f32 = 36.;
/// Height of one legend row, in pixels.
const LEGEND_ROW_PX: f32 = 28.;

/// Legend rows that fit in `height` pixels.
pub(super) fn legend_rows(height: f32) -> usize {
    ((height / LEGEND_ROW_PX).floor() as usize).max(1)
}

/// The legend, cut to `max_rows`. When rows are left out, the last line says how many.
pub(super) fn legend(
    items: Vec<Item>,
    total: u64,
    max_rows: usize,
    p: Palette,
    handle: Entity<Shell>,
    focus: Option<(&super::item_focus::ItemFocus, &App)>,
) -> Div {
    let shown = if items.len() > max_rows {
        max_rows.saturating_sub(1).max(1)
    } else {
        items.len()
    };
    let hidden = items.len() - shown;
    let mut list = div().v_flex().gap_1().flex_1().min_w_0();
    for (index, item) in items.into_iter().take(shown).enumerate() {
        let share = if total > 0 {
            item.bytes as f64 * 100.0 / total as f64
        } else {
            0.0
        };
        let mut row = div()
            .id(("legend", index))
            .h_flex()
            .gap_3()
            .items_center()
            .py_1()
            .child(div().size(px(10.)).rounded(p.radius_sm).bg(item.color))
            .child(div().flex_1().text_sm().child(item.name.clone()))
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(format!("{}  {share:.1}%", format_bytes(item.bytes))),
            );
        if let Some(node) = item.node {
            let handle = handle.clone();
            row = row.cursor_pointer().on_click(move |_, _, cx| {
                handle.update(cx, |shell, cx| shell.focus_on(node, cx));
            });
        }
        if let (Some(node), Some((items_focus, app))) = (item.node, focus) {
            let focus_handle = items_focus.handle(node, super::item_focus::Item::Legend, app);
            let key_handle = handle.clone();
            let spoken = format!(
                "{}, {}, {share:.1}% of this folder",
                item.name,
                format_bytes(item.bytes)
            );
            let focus_ring = p.focus;
            row = row
                .track_focus(&focus_handle)
                .tab_stop(true)
                .focus(|style| style.border_2().border_color(focus_ring))
                .role(Role::Button)
                .aria_label(spoken)
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    if super::item_focus::activation_clicks(&event.keystroke.key).is_some() {
                        key_handle.update(cx, |shell, cx| shell.focus_on(node, cx));
                        cx.stop_propagation();
                    }
                });
        }
        list = list.child(row);
    }
    if hidden > 0 {
        list = list.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!("{hidden} more")),
        );
    }
    list
}

/// Colour for a slot: chart colours in order, and muted grey for the combined "other" piece.
pub(super) fn slot_color(index: usize, is_other: bool, p: Palette) -> Hsla {
    if is_other {
        p.muted_foreground
    } else {
        p.chart[index % p.chart.len()]
    }
}

/// Header above a treemap or sunburst: the path trail with its Up button, then the zoom,
/// refresh and export controls. `zoom` is the current detail step, shown as a label.
pub(super) fn graph_header(
    files: &FileTree,
    focus: NodeId,
    handle: Entity<Shell>,
    p: Palette,
    kind: WidgetKind,
    zoom: i32,
) -> Div {
    let zoom_label = if zoom == 0 {
        "Zoom 0".to_string()
    } else {
        format!("Zoom {zoom:+}")
    };
    let step = |delta: i32, handle: Entity<Shell>| {
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            handle.update(cx, |shell, cx| shell.zoom_by(delta, cx))
        }
    };
    div()
        .h_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .items_center()
        .child(breadcrumb(files, focus, handle.clone(), p))
        .child(
            div()
                .h_flex()
                .flex_shrink_0()
                .gap_2()
                .items_center()
                .child(
                    Button::new(("zoom-out", kind as usize))
                        .outline()
                        .label("−")
                        .on_click(step(-1, handle.clone())),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted_foreground)
                        .child(zoom_label),
                )
                .child(
                    Button::new(("zoom-in", kind as usize))
                        .outline()
                        .label("+")
                        .on_click(step(1, handle.clone())),
                )
                .child(
                    Button::new(("refresh", kind as usize))
                        .outline()
                        .label("Refresh")
                        .on_click({
                            let handle = handle.clone();
                            move |_, _, cx| handle.update(cx, |shell, cx| shell.refresh_view(cx))
                        }),
                )
                .child(
                    Button::new(("export", kind as usize))
                        .outline()
                        .label("Export CSV")
                        .on_click(move |_, _, cx| {
                            handle.update(cx, |shell, cx| shell.export_view(kind, cx))
                        }),
                ),
        )
}

/// Path to the focused folder. Each folder above it is a button that moves focus there, and
/// the Up button moves to the parent.
pub(super) fn breadcrumb(
    files: &FileTree,
    focus: NodeId,
    handle: Entity<Shell>,
    p: Palette,
) -> Div {
    let chain = ancestors(files, focus);
    let last = chain.len().saturating_sub(1);
    let mut trail = div()
        .h_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .items_center()
        .overflow_hidden();
    for (index, node) in chain.into_iter().enumerate() {
        if index > 0 {
            trail = trail.child(
                div()
                    .text_sm()
                    .flex_shrink_0()
                    .text_color(p.muted_foreground)
                    .child("›"),
            );
        }
        let name = crumb_name(files, node);
        if index == last {
            trail = trail.child(
                div()
                    .text_sm()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            );
        } else {
            let handle = handle.clone();
            trail = trail.child(
                div()
                    .id(("crumb", node.index()))
                    .text_sm()
                    .flex_shrink_0()
                    .text_color(p.muted_foreground)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        handle.update(cx, |shell, cx| shell.focus_on(node, cx))
                    })
                    .child(name),
            );
        }
    }
    div()
        .h_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .items_center()
        .child(
            Button::new("focus-up")
                .outline()
                .label("Up")
                .disabled(focus == NodeId::ROOT)
                .on_click(move |_, _, cx| handle.update(cx, |shell, cx| shell.focus_up(cx))),
        )
        .child(trail)
}

/// The folders from the root down to `focus`, with `focus` last.
pub(super) fn ancestors(files: &FileTree, focus: NodeId) -> Vec<NodeId> {
    let mut chain = vec![focus];
    let mut current = focus;
    while let Some(parent) = files.node(current).and_then(|entry| entry.parent()) {
        chain.push(parent);
        current = parent;
    }
    chain.reverse();
    chain
}

/// A folder's label in the trail. The root may have no name of its own, so it falls back to
/// its path.
fn crumb_name(files: &FileTree, node: NodeId) -> String {
    let name = files
        .node(node)
        .map(|entry| entry.name().to_string_lossy().into_owned())
        .unwrap_or_default();
    if !name.is_empty() {
        return name;
    }
    files
        .path_of(node)
        .map(|path| path.display().to_string())
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| "Root".to_string())
}
