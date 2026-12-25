//! The widget card: its header, its body, the drop-zone overlay and the resize grips.

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::workspace::{DropZone, Edges, Frame, WidgetKind};

use super::{
    Shell, tour, widget_bodies,
    widgets::Palette,
    workspace::{CORNER_PX, DragPreview, EDGE_PX, Grip, HEADER_PX, WIDGET_GAP, WidgetDrag},
};

/// One widget: header, body, and the grips around it.
pub(super) fn card(
    shell: &Shell,
    kind: WidgetKind,
    frame: Frame,
    p: Palette,
    handle: Entity<Shell>,
    treemap_slot: super::treemap::Slot,
    cx: &App,
) -> Stateful<Div> {
    let name = kind.name();
    let press = handle.clone();
    // One focus handle per widget header, kept alive between frames so the keyboard can
    // reach the widget and move it without a pointer.
    let focus = shell
        .widget_focus
        .borrow_mut()
        .entry(kind)
        .or_insert_with(|| cx.focus_handle())
        .clone();
    let key_handle = handle.clone();
    let spoken = format!(
        "{} widget. Drag to move, or use the arrow keys. Press Escape to leave.",
        kind.title()
    );
    let ring = p.focus;
    let header = div()
        .id(format!("widget-header-{name}"))
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h_flex()
        .h(px(HEADER_PX))
        .flex_shrink_0()
        .px_2()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.border)
        .bg(p.background)
        .cursor_move()
        .track_focus(&focus)
        .tab_stop(true)
        .role(Role::Group)
        .aria_label(spoken)
        .focus(move |style| style.border_b_2().border_color(ring))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let zone = match event.keystroke.key.as_str() {
                "left" => Some(DropZone::Left),
                "right" => Some(DropZone::Right),
                "up" => Some(DropZone::Top),
                "down" => Some(DropZone::Bottom),
                _ => None,
            };
            if let Some(zone) = zone {
                key_handle.update(cx, |shell, cx| shell.move_widget_with_key(kind, zone, cx));
                cx.stop_propagation();
            }
        })
        .on_drag(
            WidgetDrag {
                kind,
                grip: Grip::Move,
            },
            |_, _, _, cx| cx.new(|_| DragPreview),
        )
        .child(div().text_xs().text_color(p.muted_foreground).child("⠿"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(kind.title()),
        )
        .child(close_control(kind, p, handle.clone()));

    let mut card = div()
        .absolute()
        .top(px(WIDGET_GAP / 2.0))
        .bottom(px(WIDGET_GAP / 2.0))
        .left(px(WIDGET_GAP / 2.0))
        .right(px(WIDGET_GAP / 2.0))
        .overflow_hidden()
        .rounded(p.radius)
        .border_1()
        .border_color(if shell.drag_target == Some(kind) {
            p.focus
        } else {
            p.border
        })
        .bg(p.surface)
        // A press anywhere on the widget brings it to the front and starts a drag from here.
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            press.update(cx, |shell, cx| {
                shell.raise_widget(kind, cx);
                shell.begin_widget_drag(kind, event.position);
            });
        })
        .child(header)
        .child(
            div()
                .absolute()
                .top(px(HEADER_PX))
                .bottom_0()
                .left_0()
                .right_0()
                .child(widget_bodies::body(
                    shell,
                    kind,
                    p,
                    handle,
                    treemap_slot,
                    cx,
                )),
        );
    for grip in grips(kind) {
        card = card.child(grip);
    }
    // The dragged widget lifts off the plane while it moves.
    if shell.drag_moved && shell.drag_kind == Some(kind) {
        card = card.shadow_md();
    }
    card = card.children(drop_zones(shell, kind, p));
    card = match kind {
        WidgetKind::Tree => card.children(tour::anchor(shell, tour::Target::Tree)),
        WidgetKind::Treemap => card.children(tour::anchor(shell, tour::Target::Treemap)),
        _ => card,
    };
    // The frame is the slot. The card fills it inset by half the gap on each side, so two
    // neighbours sit WIDGET_GAP apart.
    div()
        .id(format!("widget-{name}"))
        .absolute()
        .left(relative(frame.x))
        .top(relative(frame.y))
        .w(relative(frame.w))
        .h(relative(frame.h))
        .child(card)
}

/// The five drop zones drawn over the target while a move is previewed.
fn drop_zones(shell: &Shell, kind: WidgetKind, p: Palette) -> Option<Div> {
    if !shell.drag_moved || shell.drag_target != Some(kind) {
        return None;
    }
    let active = shell.drag_zone;
    let zone = |name: &'static str, z: DropZone, x: f32, y: f32, w: f32, h: f32| {
        let on = active == Some(z);
        div()
            .id(name)
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .w(relative(w))
            .h(relative(h))
            .rounded(p.radius_sm)
            .border_1()
            .border_color(if on { p.focus } else { p.border.opacity(0.45) })
            .bg(if on {
                p.focus.opacity(0.16)
            } else {
                p.surface.opacity(0.0)
            })
    };
    Some(
        div()
            .absolute()
            .size_full()
            .child(zone(
                "left",
                DropZone::Left,
                0.0,
                1.0 / 3.0,
                1.0 / 3.0,
                1.0 / 3.0,
            ))
            .child(zone(
                "right",
                DropZone::Right,
                2.0 / 3.0,
                1.0 / 3.0,
                1.0 / 3.0,
                1.0 / 3.0,
            ))
            .child(zone(
                "top",
                DropZone::Top,
                1.0 / 3.0,
                0.0,
                1.0 / 3.0,
                1.0 / 3.0,
            ))
            .child(zone(
                "bottom",
                DropZone::Bottom,
                1.0 / 3.0,
                2.0 / 3.0,
                1.0 / 3.0,
                1.0 / 3.0,
            ))
            .child(zone(
                "center",
                DropZone::Center,
                1.0 / 3.0,
                1.0 / 3.0,
                1.0 / 3.0,
                1.0 / 3.0,
            )),
    )
}

/// The × in a header. It hides the widget; View shows it again.
fn close_control(kind: WidgetKind, p: Palette, handle: Entity<Shell>) -> Stateful<Div> {
    div()
        .id(format!("widget-close-{}", kind.name()))
        .flex_shrink_0()
        .px_1()
        .rounded(p.radius_sm)
        .text_sm()
        .text_color(p.muted_foreground)
        .cursor_pointer()
        .hover(|style| style.bg(p.border).text_color(p.foreground))
        .child("×")
        .on_click(move |_, _, cx| {
            handle.update(cx, |shell, cx| shell.hide_widget(kind, cx));
        })
}

/// The four edges and four corners of a widget. Each one starts a resize of the sides it names.
fn grips(kind: WidgetKind) -> Vec<Stateful<Div>> {
    let name = kind.name();
    let grip = |part: &str, edges: Edges, cursor: CursorStyle| {
        div()
            .id(format!("widget-grip-{name}-{part}"))
            .absolute()
            .cursor(cursor)
            .on_drag(
                WidgetDrag {
                    kind,
                    grip: Grip::Resize(edges),
                },
                |_, _, _, cx| cx.new(|_| DragPreview),
            )
    };
    let edge = px(EDGE_PX);
    let corner = px(CORNER_PX);
    let side = px(CORNER_PX);
    let horizontal = CursorStyle::ResizeLeftRight;
    let vertical = CursorStyle::ResizeUpDown;
    vec![
        grip("left", Edges::LEFT, horizontal)
            .left(px(0.))
            .top(side)
            .bottom(side)
            .w(edge),
        grip("right", Edges::RIGHT, horizontal)
            .right(px(0.))
            .top(side)
            .bottom(side)
            .w(edge),
        grip("top", Edges::TOP, vertical)
            .top(px(0.))
            .left(side)
            .right(side)
            .h(edge),
        grip("bottom", Edges::BOTTOM, vertical)
            .bottom(px(0.))
            .left(side)
            .right(side)
            .h(edge),
        grip(
            "top-left",
            Edges {
                left: true,
                top: true,
                ..Edges::default()
            },
            CursorStyle::ResizeUpLeftDownRight,
        )
        .left(px(0.))
        .top(px(0.))
        .size(corner),
        grip(
            "top-right",
            Edges {
                right: true,
                top: true,
                ..Edges::default()
            },
            CursorStyle::ResizeUpRightDownLeft,
        )
        .right(px(0.))
        .top(px(0.))
        .size(corner),
        grip(
            "bottom-left",
            Edges {
                left: true,
                bottom: true,
                ..Edges::default()
            },
            CursorStyle::ResizeUpRightDownLeft,
        )
        .left(px(0.))
        .bottom(px(0.))
        .size(corner),
        grip(
            "bottom-right",
            Edges {
                right: true,
                bottom: true,
                ..Edges::default()
            },
            CursorStyle::ResizeUpLeftDownRight,
        )
        .right(px(0.))
        .bottom(px(0.))
        .size(corner),
    ]
}
