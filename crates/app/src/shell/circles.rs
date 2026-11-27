//! Circle packing: the focused folder's tree as nested circles. A leaf's area tracks its size,
//! and a folder's circle encloses its children. Hover shows name and size, click selects,
//! double-click enters a folder, and right-click opens the tile menu.

use gpui_kit::component::{tooltip::Tooltip, *};
use gpui_kit::*;
use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use super::{
    Shell,
    treemap::{CRUMB_PX, DIMMED, Look},
    views::breadcrumb,
    widgets::*,
};
use crate::{explore, packing, scan::format_bytes};

/// Top-level items packed, children packed inside each, and nesting levels drawn.
const CIRCLE_TOP: usize = 16;
const CIRCLE_CHILDREN: usize = 12;
const CIRCLE_RINGS: u32 = 3;
/// Circles whose diameter is at least this many pixels show their name.
const LABEL_MIN_PX: f32 = 56.0;

/// A packed item: the node, and the top-level slot it descends from (for colour).
type Item = (NodeId, usize);

/// Circle packing page for the focused folder: a breadcrumb over a square board.
pub fn circle_page(
    files: &FileTree,
    focus: NodeId,
    handle: Entity<Shell>,
    p: Palette,
    look: Look<'_>,
) -> Div {
    let basis = look.basis;
    let top: Vec<(Item, f64)> = explore::sized_children(files, focus, CIRCLE_TOP, basis)
        .into_iter()
        .enumerate()
        .map(|(slot, (node, bytes))| ((node, slot), bytes))
        .collect();
    let children_of = |(node, slot): &Item| {
        explore::sized_children(files, *node, CIRCLE_CHILDREN, basis)
            .into_iter()
            .map(|(child, bytes)| ((child, *slot), bytes))
            .collect()
    };
    let packed = packing::layout(&top, CIRCLE_RINGS, &children_of);
    let focus_total = explore::bytes_of(files, focus, basis);

    // The board is a square that fits under the breadcrumb and inside the widget's width.
    let board_h = (look.room.h - CRUMB_PX).max(40.0);
    let side = board_h.min(look.room.w).max(60.0);
    let mut board = div()
        .relative()
        .w(px(side))
        .h(px(side))
        .flex_shrink_0()
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.surface);
    for (index, circle) in packed.iter().enumerate() {
        let ctx = CircleCtx {
            files,
            side,
            focus_total,
            handle: &handle,
            p,
            look: &look,
        };
        board = board.child(circle_view(&ctx, circle, index));
    }

    div()
        .v_flex()
        .gap_3()
        .child(breadcrumb(files, focus, handle.clone(), p))
        .child(board)
}

/// What every circle of one packing draws from.
struct CircleCtx<'a, 'b> {
    files: &'a FileTree,
    side: f32,
    focus_total: u64,
    handle: &'a Entity<Shell>,
    p: Palette,
    look: &'a Look<'b>,
}

/// One circle. The packing lies in the unit circle, so its box maps to the board's unit
/// square as `(x - r + 1) / 2` and width `r`. Deeper circles are drawn later, so they sit on
/// top of the circle that encloses them.
fn circle_view(
    ctx: &CircleCtx<'_, '_>,
    packed: &packing::Packed<Item>,
    index: usize,
) -> Stateful<Div> {
    let (files, side, focus_total, handle, p, look) = (
        ctx.files,
        ctx.side,
        ctx.focus_total,
        ctx.handle,
        ctx.p,
        ctx.look,
    );
    let (node, slot) = packed.item;
    let circle = packed.circle;
    let r = circle.r as f32;
    let left = ((circle.x - circle.r + 1.0) / 2.0) as f32;
    let top = ((circle.y - circle.r + 1.0) / 2.0) as f32;
    let bytes = explore::bytes_of(files, node, look.basis);
    let (name, is_dir) = files
        .node(node)
        .map(|entry| {
            (
                entry.name().to_string_lossy().into_owned(),
                entry.kind() == EntryKind::Directory,
            )
        })
        .unwrap_or_default();
    let share = if focus_total > 0 {
        bytes as f64 * 100.0 / focus_total as f64
    } else {
        0.0
    };
    let tip = format!(
        "{name}\n{}  ·  {share:.1}% of this folder\n{}",
        format_bytes(bytes),
        if is_dir { "Folder" } else { "File" }
    );
    // Deeper circles are more opaque, so each folder reads as a group inside its parent.
    let base = p.chart[slot % p.chart.len()].opacity((0.2 + 0.25 * packed.depth as f32).min(0.9));
    let fill = if look.query.is_active() && !look.query.shows(node) {
        base.opacity(DIMMED)
    } else {
        base
    };
    let border = if look.selected == Some(node) {
        p.foreground
    } else {
        p.background
    };
    let diameter_px = r * side;
    let mut view = div()
        .id(("circle", index))
        .absolute()
        .left(relative(left))
        .top(relative(top))
        .w(relative(r))
        .h(relative(r))
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(border)
        .bg(fill)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center();
    if diameter_px >= LABEL_MIN_PX {
        view = view.child(
            div()
                .px_2()
                .text_xs()
                .text_color(p.background)
                .truncate()
                .child(format!("{name}  {}", format_bytes(bytes))),
        );
    }
    if look.tooltips {
        view = view.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
    }
    let click_handle = handle.clone();
    let menu_handle = handle.clone();
    view.on_click(move |event: &ClickEvent, _, cx| {
        let count = event.click_count();
        click_handle.update(cx, |shell, cx| shell.click_node(node, count, cx));
        cx.stop_propagation();
    })
    .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
        let at = event.position;
        menu_handle.update(cx, |shell, cx| shell.open_menu(node, at, cx));
        cx.stop_propagation();
    })
}
