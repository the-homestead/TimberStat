//! The Largest files widget: the biggest files under the focused folder, at any depth. A click
//! selects a file, so the delete, properties and show-in-explorer keys act on it; a double click
//! or Enter opens the folder that holds it; a right click opens the file menu.

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    tooltip::Tooltip,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;
use timberstat_filesystem::NodeId;

use super::{Shell, widgets::*};
use crate::{
    insights::BigFile,
    scan::{format_bytes, format_count},
    tree_model,
};

const ROW_PX: f32 = 40.0;
const SIZE_PX: f32 = 84.0;
const SHARE_PX: f32 = 52.0;
const MODIFIED_PX: f32 = 120.0;
/// The Modified column in a narrow list: the day without the time.
const DAY_PX: f32 = 76.0;
/// A list narrower than this leaves out the share and the time, so names stay readable.
const NARROW_PX: f32 = 480.0;
/// Rows that Page Up and Page Down move.
const PAGE: usize = 10;

/// How the list is ordered and where it is scrolled to.
#[derive(Default)]
pub(super) struct LargestUi {
    /// Oldest first among the largest files, instead of largest first.
    pub(super) oldest_first: bool,
    scroll: UniformListScrollHandle,
}

impl Shell {
    /// The files to list: still in the tree, matching the search, in the chosen order.
    pub(super) fn largest_files(&self) -> Vec<&BigFile> {
        let (Some(files), Some(insights)) = (self.tree.as_deref(), self.insights.as_deref()) else {
            return Vec::new();
        };
        let mut rows: Vec<&BigFile> = insights
            .largest
            .iter()
            .filter(|file| files.is_attached(file.node))
            .filter(|file| !self.query.is_active() || self.query.shows(file.node))
            .collect();
        if self.largest.oldest_first {
            // Files without a date go last: their age is not known.
            rows.sort_by_key(|file| file.modified.unwrap_or(i64::MAX));
        }
        rows
    }

    pub(super) fn sort_largest(&mut self, oldest_first: bool, cx: &mut Context<Self>) {
        self.largest.oldest_first = oldest_first;
        self.largest.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Moves the selection with the keyboard. Returns true when the key was used.
    pub(super) fn largest_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let nodes: Vec<NodeId> = self.largest_files().iter().map(|file| file.node).collect();
        let Some(last) = nodes.len().checked_sub(1) else {
            return false;
        };
        let current = self
            .selected
            .and_then(|selected| nodes.iter().position(|node| *node == selected));
        let next = match (key, current) {
            ("enter", Some(at)) => {
                self.duplicate_click(nodes[at], 2, cx);
                return true;
            }
            ("home", _) | ("down" | "pagedown", None) => 0,
            ("end", _) | ("up" | "pageup", None) => last,
            ("down", Some(at)) => at + 1,
            ("up", Some(at)) => at.saturating_sub(1),
            ("pagedown", Some(at)) => at + PAGE,
            ("pageup", Some(at)) => at.saturating_sub(PAGE),
            _ => return false,
        }
        .min(last);
        self.selected = Some(nodes[next]);
        self.largest
            .scroll
            .scroll_to_item(next, ScrollStrategy::Center);
        cx.notify();
        true
    }
}

pub(super) fn body(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let insights = match super::insights_view::ready(shell, WidgetKind::LargestFiles, p) {
        Ok(insights) => insights,
        Err(empty) => return empty,
    };
    let rows: Vec<BigFile> = shell.largest_files().into_iter().cloned().collect();
    let listed: u64 = rows.iter().map(|file| file.bytes).sum();
    let total = insights.bytes.max(1);
    let caption = if shell.query.is_active() {
        format!(
            "{} of the {} largest files match the search",
            format_count(rows.len() as u64),
            format_count(insights.largest.len() as u64)
        )
    } else {
        format!(
            "{} of {} files hold {} ({:.0}%)",
            format_count(rows.len() as u64),
            format_count(insights.files),
            format_bytes(listed),
            listed as f64 * 100.0 / total as f64
        )
    };
    let selected = shell.selected;
    let reached = rows.iter().position(|file| Some(file.node) == selected);
    let spoken = match reached {
        Some(at) => format!(
            "Largest files. {} of {}: {}, {}, in {}.",
            at + 1,
            rows.len(),
            rows[at].name,
            format_bytes(rows[at].bytes),
            rows[at].folder
        ),
        None => {
            "Largest files. Up and Down move between files, Enter opens a file's folder.".into()
        }
    };
    let oldest = shell.largest.oldest_first;
    let narrow = super::widget_bodies::room(shell, WidgetKind::LargestFiles).w < NARROW_PX;
    let count = rows.len();
    let keys = handle.clone();
    let list_handle = handle.clone();
    div()
        .size_full()
        .v_flex()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .truncate()
                .child(caption),
        )
        .child(
            div()
                .h_flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .px_2()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(div().flex_1().min_w_0().child("File"))
                .child(sort_button(
                    "largest-by-age",
                    "Modified",
                    "Oldest first",
                    if narrow { DAY_PX } else { MODIFIED_PX },
                    oldest,
                    true,
                    handle.clone(),
                ))
                .when(!narrow, |header| {
                    header.child(
                        div()
                            .w(px(SHARE_PX))
                            .flex_shrink_0()
                            .text_right()
                            .child("Share"),
                    )
                })
                .child(sort_button(
                    "largest-by-size",
                    "Size",
                    "Largest first",
                    SIZE_PX,
                    !oldest,
                    false,
                    handle,
                )),
        )
        .child(
            div()
                .id("largest-files")
                .flex_1()
                .min_h_0()
                .tab_index(0)
                .role(Role::Group)
                .aria_label(spoken)
                .rounded(p.radius)
                .border_2()
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |style| style.border_color(p.focus))
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    let key = event.keystroke.key.clone();
                    if keys.update(cx, |shell, cx| shell.largest_key(&key, cx)) {
                        cx.stop_propagation();
                    }
                })
                .when(count == 0, |list| {
                    list.child(
                        div()
                            .p_2()
                            .text_sm()
                            .text_color(p.muted_foreground)
                            .child("None of these files match the search."),
                    )
                })
                .child(
                    uniform_list("largest-rows", count, move |range, _, _| {
                        range
                            .map(|index| {
                                let file = &rows[index];
                                let selected = Some(file.node) == selected;
                                row(file, selected, narrow, total, p, list_handle.clone())
                            })
                            .collect::<Vec<_>>()
                    })
                    .track_scroll(&shell.largest.scroll)
                    .size_full(),
                ),
        )
}

/// A column title that orders the list by that column.
fn sort_button(
    id: &'static str,
    label: &'static str,
    order: &'static str,
    width: f32,
    active: bool,
    oldest_first: bool,
    handle: Entity<Shell>,
) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .h_flex()
        .justify_end()
        .child(
            Button::new(id)
                .ghost()
                .xsmall()
                .label(if active {
                    format!("{label} ▾")
                } else {
                    label.to_string()
                })
                .accessibility_label(format!("{label}, {order}"))
                .toggled(active)
                .tooltip(order)
                .on_click(move |_, _, cx| {
                    handle.update(cx, |shell, cx| shell.sort_largest(oldest_first, cx));
                }),
        )
}

/// One file: its name over its folder, when it was changed, its share and its size.
fn row(
    file: &BigFile,
    selected: bool,
    narrow: bool,
    total: u64,
    p: Palette,
    handle: Entity<Shell>,
) -> Stateful<Div> {
    let node = file.node;
    let menu = handle.clone();
    let path = SharedString::from(
        std::path::Path::new(&file.folder)
            .join(&file.name)
            .display()
            .to_string(),
    );
    let modified = file
        .modified
        .map_or_else(|| "—".to_string(), tree_model::format_modified);
    let cell = |width: f32, text: String| {
        div()
            .w(px(width))
            .flex_shrink_0()
            .text_right()
            .text_xs()
            .text_color(p.muted_foreground)
            .child(text)
    };
    div()
        .id(("largest-file", node.index()))
        .h(px(ROW_PX))
        .w_full()
        .h_flex()
        .items_center()
        .gap_2()
        .px_2()
        .rounded(p.radius_sm)
        .border_1()
        .border_color(if selected {
            p.chart[0]
        } else {
            gpui_kit::transparent_black()
        })
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(path.clone()).build(window, cx))
        .hover(|style| style.bg(p.border.opacity(0.35)))
        .on_click(move |event: &ClickEvent, _, cx| {
            let count = event.click_count();
            handle.update(cx, |shell, cx| shell.duplicate_click(node, count, cx));
        })
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
            let at = event.position;
            menu.update(cx, |shell, cx| shell.open_menu(node, at, cx));
            cx.stop_propagation();
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .v_flex()
                .child(div().text_sm().truncate().child(file.name.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .child(file.folder.clone()),
                ),
        )
        .child(if narrow {
            // "2026-01-31 12:00": the day is everything before the space.
            let day = modified.split(' ').next().unwrap_or_default();
            cell(DAY_PX, day.to_string())
        } else {
            cell(MODIFIED_PX, modified)
        })
        .when(!narrow, |row| {
            row.child(cell(
                SHARE_PX,
                format!("{:.1}%", file.bytes as f64 * 100.0 / total as f64),
            ))
        })
        .child(
            div()
                .w(px(SIZE_PX))
                .flex_shrink_0()
                .text_right()
                .text_sm()
                .child(format_bytes(file.bytes)),
        )
}
