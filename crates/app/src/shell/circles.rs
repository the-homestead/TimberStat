//! Circle packing: the focused folder's tree as nested circles. A leaf's area tracks its size,
//! and a folder's circle encloses its children. Hover shows name and size, click selects,
//! double-click enters a folder, and right-click opens the tile menu.

use gpui_kit::component::*;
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

/// A packed item: the node, and the top-level slot it descends from (for color).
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

    // A square packing board beside a ranked rail. Wide widgets use the rail; narrow ones
    // keep the whole pane for the board.
    let board_h = (look.room.h - CRUMB_PX).max(40.0);
    let wide = look.room.w >= 560.0;
    let side = if wide {
        board_h.min(look.room.w - 240.0)
    } else {
        board_h.min(look.room.w)
    }
    .max(60.0);
    let mut board = div()
        .relative()
        .w(px(side))
        .h(px(side))
        .flex_shrink_0()
        .rounded(p.radius_lg)
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.surface);
    for (index, circle) in packed.iter().enumerate() {
        let ctx = CircleCtx {
            files,
            side,
            handle: &handle,
            p,
            look: &look,
        };
        board = board.child(circle_view(&ctx, circle, index));
    }

    let mut rail = div().v_flex().flex_1().min_w_0().gap_2().child(
        div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted_foreground)
            .child("LARGEST HERE"),
    );
    for ((node, slot), bytes) in top.iter().take(8) {
        let name = files
            .name(*node)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let share = if focus_total > 0 {
            *bytes * 100.0 / focus_total as f64
        } else {
            0.0
        };
        rail = rail.child(
            div()
                .v_flex()
                .gap_1()
                .child(
                    div()
                        .h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .size(px(9.))
                                .rounded(p.radius_sm)
                                .bg(p.chart[*slot % p.chart.len()]),
                        )
                        .child(div().flex_1().min_w_0().truncate().text_sm().child(name))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(format_bytes(*bytes as u64)),
                        ),
                )
                .child(
                    div()
                        .h(px(3.))
                        .w_full()
                        .rounded(p.radius_sm)
                        .bg(p.border)
                        .child(
                            div()
                                .h_full()
                                .w(relative((share / 100.0).clamp(0.0, 1.0) as f32))
                                .rounded(p.radius_sm)
                                .bg(p.chart[*slot % p.chart.len()]),
                        ),
                ),
        );
    }

    let mut page = div().h_flex().gap_3().child(
        div()
            .v_flex()
            .gap_3()
            .child(breadcrumb(files, focus, handle.clone(), p))
            .child(board),
    );
    if wide {
        page = page.child(rail);
    }
    page
}

/// What every circle of one packing draws from.
struct CircleCtx<'a, 'b> {
    files: &'a FileTree,
    side: f32,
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
    let (files, side, handle, p, look) = (ctx.files, ctx.side, ctx.handle, ctx.p, ctx.look);
    let (node, slot) = packed.item;
    let circle = packed.circle;
    let r = circle.r as f32;
    let left = ((circle.x - circle.r + 1.0) / 2.0) as f32;
    let top = ((circle.y - circle.r + 1.0) / 2.0) as f32;
    let bytes = explore::bytes_of(files, node, look.basis);
    let (name, _) = files
        .node(node)
        .map(|entry| {
            (
                files
                    .name(node)
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                entry.kind() == EntryKind::Directory,
            )
        })
        .unwrap_or_default();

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
