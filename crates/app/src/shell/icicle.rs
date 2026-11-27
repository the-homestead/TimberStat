//! Icicle: the focused folder's tree as depth rows. Each box is as wide as its arc in the
//! sunburst, and each row is one level deeper. Hover shows name and size, click selects,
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
use crate::{explore, layout, partition, scan::format_bytes};

/// Top-level folders and files drawn, and children drawn under each.
const ICICLE_TOP: usize = 16;
const ICICLE_CHILDREN: usize = 24;
/// Depth rows drawn, the focused folder's children being row one.
const ICICLE_ROWS: u32 = 4;
/// Narrowest box drawn, as a fraction of the board width.
const ICICLE_MIN_SPAN: f64 = 0.002;

/// Icicle page for the focused folder: a breadcrumb over the rows.
pub fn icicle_page(
    files: &FileTree,
    focus: NodeId,
    handle: Entity<Shell>,
    p: Palette,
    look: Look<'_>,
) -> Div {
    let basis = look.basis;
    let top = explore::sized_children(files, focus, ICICLE_TOP, basis);
    let children_of = |node: &NodeId| explore::sized_children(files, *node, ICICLE_CHILDREN, basis);
    let arcs = layout::sunburst(&top, ICICLE_ROWS, ICICLE_MIN_SPAN, &children_of);
    let boxes = partition::icicle(&arcs, ICICLE_ROWS);
    let focus_total = explore::bytes_of(files, focus, basis);

    let board_h = (look.room.h - CRUMB_PX).max(40.0);
    let mut board = div()
        .relative()
        .w_full()
        .h(px(board_h))
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.surface);
    let ctx = BoxCtx {
        files,
        focus_total,
        handle: &handle,
        p,
        look: &look,
    };
    for (index, (arc, rect)) in arcs.iter().zip(boxes).enumerate() {
        board = board.child(icicle_box(&ctx, arc, rect, index));
    }

    div()
        .v_flex()
        .gap_3()
        .child(breadcrumb(files, focus, handle.clone(), p))
        .child(board)
}

/// What every box of one icicle draws from.
struct BoxCtx<'a, 'b> {
    files: &'a FileTree,
    focus_total: u64,
    handle: &'a Entity<Shell>,
    p: Palette,
    look: &'a Look<'b>,
}

/// One box of the icicle: coloured by its top-level slot, faded with depth, dimmed when a
/// search is active and it does not match.
fn icicle_box(
    ctx: &BoxCtx<'_, '_>,
    arc: &layout::Arc<NodeId>,
    rect: layout::Rect,
    index: usize,
) -> Stateful<Div> {
    let (files, focus_total, handle, p, look) =
        (ctx.files, ctx.focus_total, ctx.handle, ctx.p, ctx.look);
    let node = arc.item;
    let bytes = explore::bytes_of(files, node, look.basis);
    let name = files
        .node(node)
        .map(|entry| entry.name().to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_dir = files
        .node(node)
        .is_some_and(|entry| entry.kind() == EntryKind::Directory);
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
    let base = p.chart[arc.slot % p.chart.len()].opacity(1.0 - 0.15 * (arc.depth - 1) as f32);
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
    let label = format!("{name}  {}", format_bytes(bytes));

    let mut view = div()
        .id(("icicle", index))
        .absolute()
        .left(relative(rect.x as f32))
        .top(relative(rect.y as f32))
        .w(relative(rect.w as f32))
        .h(relative(rect.h as f32))
        .overflow_hidden()
        .border_1()
        .border_color(border)
        .bg(fill)
        .p_1()
        .cursor_pointer()
        .child(
            div()
                .text_xs()
                .text_color(p.background)
                .truncate()
                .child(label),
        );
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
