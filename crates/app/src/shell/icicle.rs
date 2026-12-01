//! Icicle: the focused folder's tree as depth rows. Each box is as wide as its arc in the
//! sunburst, and each row is one level deeper. Hover shows name and size, click selects,
//! double-click enters a folder, and right-click opens the tile menu.

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_filesystem::{FileTree, NodeId};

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

    let board_h = (look.room.h - CRUMB_PX).max(40.0);
    let mut board = div()
        .relative()
        .w_full()
        .h(px(board_h))
        .rounded(p.radius_lg)
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.surface);
    let ctx = BoxCtx {
        files,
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
    let (files, handle, p, look) = (ctx.files, ctx.handle, ctx.p, ctx.look);
    let node = arc.item;
    let bytes = explore::bytes_of(files, node, look.basis);
    let name = files
        .node(node)
        .map(|entry| entry.name().to_string_lossy().into_owned())
        .unwrap_or_default();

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
    let move_handle = handle.clone();
    let leave_handle = handle.clone();
    view = view
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
            move_handle.update(cx, |shell, cx| shell.hover_node(node, event.position, cx));
        })
        .on_hover(move |hovered: &bool, _, cx| {
            if !*hovered {
                leave_handle.update(cx, |shell, cx| shell.leave_node(cx));
            }
        });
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
