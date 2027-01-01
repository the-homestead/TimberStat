//! What each widget shows inside its body: the folder tree with its status line, the scan
//! summary, and the treemap, sunburst and pie for the focused folder.

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    scroll::*,
    *,
};
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;

use super::{
    Phase, Shell, archive_view, compare_view, dev_storage_view, duplicates_view, empty_state,
    extensions_view, files_tree, largest_view, render::summary_content, rings, treemap, views,
    widgets::*,
};
use crate::{explore, scan::format_count};

/// Height of the status line above the folder tree, in pixels.
const STATUS_PX: f32 = 22.0;

/// The inner size of a widget body, in pixels. Graphs size themselves from it, so they fit
/// the widget instead of being drawn at a fixed size and cut off.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    pub(super) w: f32,
    pub(super) h: f32,
}

/// Pixels a body loses to the 2px gap, its padding and borders, across and down. The header
/// is added on top of the vertical figure.
const CHROME_W: f32 = 2.0 * PAD_PX + 6.0;
const CHROME_H: f32 = 2.0 * PAD_PX + 6.0;
/// Space between a widget's edge and its content, in pixels.
const PAD_PX: f32 = 9.0;
/// Room kept clear on the right of scrolling content, so the scrollbar does not cover text.
pub(super) const SCROLL_GUTTER_PX: f32 = 12.0;

/// The room inside `kind`'s body: measured on the last frame, or estimated from its frame
/// before the first measurement.
pub(super) fn room(shell: &Shell, kind: WidgetKind) -> Room {
    if let Some(&(w, h)) = shell.widget_rooms.borrow().get(&kind) {
        return Room { w, h };
    }
    match (shell.layout.frame(kind), shell.workspace_bounds.get()) {
        (Some(frame), Some(bounds)) => Room {
            w: (frame.w * f32::from(bounds.size.width) - CHROME_W).max(0.0),
            h: (frame.h * f32::from(bounds.size.height) - CHROME_H - super::workspace::HEADER_PX)
                .max(0.0),
        },
        // Before the first layout: a middling size, corrected on the next frame.
        _ => Room { w: 400.0, h: 300.0 },
    }
}

/// A box that fills its parent exactly. Absolute insets give a definite size, which a flex or
/// percentage height does not always give the list inside it.
fn fill() -> Div {
    div().absolute().top_0().bottom_0().left_0().right_0()
}

/// The body of one widget. Only list widgets (Summary, Extensions) scroll.
pub(super) fn body(
    shell: &Shell,
    kind: WidgetKind,
    p: Palette,
    handle: Entity<Shell>,
    treemap_slot: treemap::Slot,
    cx: &App,
) -> Div {
    let inner = match kind {
        WidgetKind::Tree => tree(shell, p, handle),
        WidgetKind::Summary if matches!(shell.phase, Phase::Idle) => {
            empty_state::no_scan(shell, handle)
        }
        WidgetKind::Summary => summary_content(&shell.phase, p, handle),
        WidgetKind::Extensions => extensions_view::body(shell, p, handle),
        WidgetKind::Treemap
        | WidgetKind::Sunburst
        | WidgetKind::Pie
        | WidgetKind::SliceDice
        | WidgetKind::BinaryTreemap
        | WidgetKind::Icicle
        | WidgetKind::CirclePacking => graph(shell, kind, p, handle, treemap_slot, cx),
        WidgetKind::Duplicates => duplicates_view::body(shell, p, handle),
        WidgetKind::Compare => compare_view::body(shell, p, handle),
        WidgetKind::Archive => archive_view::body(shell, p, handle),
        WidgetKind::DevStorage => dev_storage_view::body(shell, p, handle),
        WidgetKind::LargestFiles => largest_view::body(shell, p, handle),
        WidgetKind::Heatmap => super::insights_view::heatmap(shell, p),
        WidgetKind::Timeline => super::insights_view::timeline(shell, p),
        WidgetKind::Composition => super::insights_view::composition(shell, p),
    };
    // The content box sits PAD_PX inside the widget. Padding on an absolute box would not move
    // absolute children, so the gap is an inset instead.
    let rooms = shell.widget_rooms.clone();
    // Measures the content box. When its size changes, the next frame lays out from it.
    let probe = canvas(
        move |bounds, window, _| {
            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let old = rooms.borrow_mut().insert(kind, size);
            let moved =
                old.is_none_or(|(w, h)| (w - size.0).abs() > 0.5 || (h - size.1).abs() > 0.5);
            if moved {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .bottom_0()
    .left_0()
    .right_0();
    let content = div()
        .absolute()
        .top(px(PAD_PX))
        .bottom(px(PAD_PX))
        .left(px(PAD_PX))
        .right(px(PAD_PX))
        .debug_selector(|| "widget-content".into())
        .child(probe);
    // Graphs size themselves to the room and clip as a guard. Lists scroll only when the widget
    // is too small for them.
    match kind {
        WidgetKind::Tree
        | WidgetKind::Treemap
        | WidgetKind::Sunburst
        | WidgetKind::Pie
        | WidgetKind::SliceDice
        | WidgetKind::BinaryTreemap
        | WidgetKind::Icicle
        | WidgetKind::CirclePacking
        // Scrolls by itself: only the rows on screen are built.
        | WidgetKind::LargestFiles => fill().child(content.overflow_hidden().child(inner)),
        WidgetKind::Summary
        | WidgetKind::Extensions
        | WidgetKind::Duplicates
        | WidgetKind::Compare
        | WidgetKind::Archive
        | WidgetKind::DevStorage
        | WidgetKind::Heatmap
        | WidgetKind::Timeline
        | WidgetKind::Composition => fill().child(
            content.child(
                div()
                    .id(("widget-scroll", kind as usize))
                    .size_full()
                    .overflow_y_scrollbar()
                    .child(div().pr(px(SCROLL_GUTTER_PX)).child(inner)),
            ),
        ),
    }
}

/// The folder tree with the line above it: what the scan finished, a warning for partial
/// totals, and how many items in the scan match the search.
fn tree(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let (Some(files), Some(state)) = (shell.tree.clone(), shell.tree_state.clone()) else {
        return empty_state::no_folders(shell, handle);
    };
    let count = shell.query.is_active().then(|| shell.query.match_count());
    let room = room(shell, WidgetKind::Tree);
    div()
        .relative()
        .size_full()
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(STATUS_PX))
                .child(tree_status(shell, p, count, handle.clone())),
        )
        .child(
            div()
                .absolute()
                .top(px(STATUS_PX + 4.0))
                .bottom_0()
                .left_0()
                .right_0()
                .child(files_tree::files_view(
                    &state,
                    files,
                    p,
                    handle,
                    // Less the two border pixels.
                    shell.tree_columns.fit(room.w - 2.0),
                    files_tree::FilesLook {
                        height: (room.h - STATUS_PX - 4.0).max(0.0),
                        sort: shell.tree_sort,
                        marked: std::sync::Arc::new(shell.nav.marked.clone()),
                    },
                )),
        )
}

fn tree_status(shell: &Shell, p: Palette, count: Option<usize>, handle: Entity<Shell>) -> Div {
    let (mut status, partial) = scan_status(shell);
    let available = shell.tree.as_deref().is_some_and(explore::allocated_known);
    if !available && !status.is_empty() {
        status.push_str(" · on-disk sizes need a Fast scan");
    }
    let dated = shell.tree.as_deref().is_some_and(explore::modified_known);
    if !dated && !status.is_empty() {
        status.push_str(" · modified dates need a Walk scan");
    }
    // The last export or refresh reports here, on the line the user already reads.
    if let Some(note) = &shell.view_note {
        status.push_str(" · ");
        status.push_str(note);
    }
    // One line. The scan text gives way first and ends in an ellipsis; the partial flag and
    // the match count keep their width.
    let mut row = div()
        .h_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .items_center()
        .text_xs()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(p.muted_foreground)
                .child(status),
        );
    if partial {
        row = row.child(
            div()
                .flex_shrink_0()
                .text_color(p.warning)
                .child("Partial totals"),
        );
    }
    if let Some(count) = count {
        row = row.child(
            div()
                .flex_shrink_0()
                .text_color(p.muted_foreground)
                .child(match_text(count)),
        );
    }
    row = row.child(tree_actions(shell, handle));
    row
}

/// The Hidden toggle and the in-tree Refresh, at the end of the tree's status line.
fn tree_actions(shell: &Shell, handle: Entity<Shell>) -> Div {
    let hidden_handle = handle.clone();
    let collapse_handle = handle.clone();
    let refresh_handle = handle;
    let hidden_label = if shell.tree_show_hidden {
        "Hide hidden items"
    } else {
        "Show hidden items"
    };
    div()
        .h_flex()
        .flex_shrink_0()
        .gap_2()
        .child(
            Button::new("tree-hidden")
                .small()
                .ghost()
                .icon(if shell.tree_show_hidden {
                    Glyph::Eye
                } else {
                    Glyph::EyeOff
                })
                .selected(shell.tree_show_hidden)
                .toggled(shell.tree_show_hidden)
                .tooltip(hidden_label)
                .accessibility_label(hidden_label)
                .on_click(move |_, _, cx| {
                    hidden_handle.update(cx, |shell, cx| shell.toggle_tree_hidden(cx));
                }),
        )
        .child(
            Button::new("tree-collapse-all")
                .small()
                .outline()
                .label("Collapse all")
                .disabled(shell.tree_expanded.is_empty())
                .on_click(move |_, _, cx| {
                    collapse_handle.update(cx, |shell, cx| shell.collapse_all_tree(cx));
                }),
        )
        .child(
            Button::new("tree-refresh")
                .small()
                .outline()
                .label("Refresh")
                .on_click(move |_, _, cx| {
                    refresh_handle.update(cx, |shell, cx| shell.refresh_scan(cx));
                }),
        )
}

/// What the last scan finished, and whether its totals are partial.
fn scan_status(shell: &Shell) -> (String, bool) {
    match &shell.phase {
        Phase::Walked(summary) => (
            format!(
                "Walk complete: {} files, {} folders",
                format_count(summary.files),
                format_count(summary.directories)
            ),
            !summary.complete,
        ),
        Phase::FastDone(summary) => (
            format!(
                "Fast read complete: {} files, {} folders",
                format_count(summary.files),
                format_count(summary.directories)
            ),
            !summary.complete,
        ),
        Phase::Imported(summary) => (
            format!(
                "Imported snapshot: {} files, {} folders",
                format_count(summary.files),
                format_count(summary.directories)
            ),
            !summary.complete,
        ),
        _ => (String::new(), false),
    }
}

fn match_text(count: usize) -> String {
    match count {
        0 => "No item matches".to_string(),
        1 => "1 item matches".to_string(),
        n => format!("{} items match", format_count(n as u64)),
    }
}

/// A graph for the focused folder. Without a tree there is nothing to draw.
fn graph(
    shell: &Shell,
    kind: WidgetKind,
    p: Palette,
    handle: Entity<Shell>,
    treemap_slot: treemap::Slot,
    cx: &App,
) -> Div {
    let Some(files) = shell.chart_tree() else {
        return empty_state::no_tree(kind, shell.is_scanning());
    };
    match kind {
        WidgetKind::Treemap | WidgetKind::SliceDice | WidgetKind::BinaryTreemap => {
            treemap::treemap_page(
                &files,
                shell.focus,
                handle,
                p,
                look(shell, kind, cx),
                &treemap_slot,
            )
        }
        WidgetKind::Icicle => {
            super::icicle::icicle_page(&files, shell.focus, handle, p, look(shell, kind, cx))
        }
        WidgetKind::CirclePacking => {
            super::circles::circle_page(&files, shell.focus, handle, p, look(shell, kind, cx))
        }
        WidgetKind::Sunburst => rings::sunburst_page(
            &files,
            shell.focus,
            handle,
            p,
            look(shell, kind, cx),
            shell
                .sunburst_hover
                .filter(|_| shell.menu.is_none() && !shell.delete.is_modal()),
            shell.sunburst_bounds.clone(),
        ),
        _ => views::pie_card(
            &files,
            shell.focus,
            p,
            handle,
            shell.basis,
            room(shell, kind),
            shell.live_tween(),
        ),
    }
}

/// How the treemap and sunburst draw right now.
pub(super) fn look<'a>(shell: &'a Shell, kind: WidgetKind, cx: &'a App) -> treemap::Look<'a> {
    treemap::Look {
        room: room(shell, kind),
        basis: shell.basis,
        query: &shell.query,
        selected: shell.selected,
        tooltips: shell.menu.is_none() && !shell.delete.is_modal(),
        kind,
        rings: shell.rings_now(),
        zoom: shell.zoom,
        live: shell.live_tween(),
        algorithm: treemap::algorithm_for(kind),
        items: &shell.item_focus,
        cx,
        color_mode: shell.color_mode,
        legend: shell.treemap_legend,
        scheme: shell.treemap_scheme.as_ref(),
        free: shell.drive_free,
    }
}
