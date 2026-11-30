//! The visualization workspace. Each visualization is a widget: a panel with a header to drag,
//! edges and corners to resize, and a close control. The View menu adds closed widgets back.
//! The layout itself (frames, stacking, validation) lives in `timberstat_core::workspace`; this file
//! draws it, turns pointer drags into frame changes, and saves the result off the UI thread.

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::workspace::{Edges, Frame, WidgetKind};

use super::{Shell, empty_state, widget_bodies, widgets::*};

/// Smallest widget a drag may make, in pixels.
const MIN_WIDTH_PX: f32 = 180.;
const MIN_HEIGHT_PX: f32 = 120.;
/// Height of a widget's header bar.
pub(super) const HEADER_PX: f32 = 28.;
/// Thickness of an edge grip, and the side of a corner grip.
const EDGE_PX: f32 = 6.;
const CORNER_PX: f32 = 12.;

/// What a drag on a widget does to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// Dragging the header moves the widget.
    Move,
    /// Dragging an edge or corner resizes the sides it names.
    Resize(Edges),
}

/// The payload of a widget drag: which widget, and what the drag does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidgetDrag {
    pub kind: WidgetKind,
    pub grip: Grip,
}

/// Where a widget drag began. Each move is measured from here, so a drag never drifts.
#[derive(Clone, Debug)]
pub struct DragStart {
    pub pos: Point<Pixels>,
    /// The whole layout when the drag began. Each move is computed from it, not compounded.
    pub layout: timberstat_core::workspace::WorkspaceLayout,
}

/// The view GPUI shows under the pointer while a drag runs. The widget itself moves, so the
/// preview is empty.
struct DragPreview;

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_0()
    }
}

impl Shell {
    /// Shows a hidden widget, or hides a shown one. Used by the View menu.
    pub fn toggle_widget(&mut self, kind: WidgetKind, cx: &mut Context<Self>) {
        if !self.layout.hide(kind) {
            self.layout.show(kind);
        }
        self.layout_changed(cx);
    }

    /// Hides a widget from its close control.
    pub fn hide_widget(&mut self, kind: WidgetKind, cx: &mut Context<Self>) {
        if self.layout.hide(kind) {
            self.layout_changed(cx);
        }
    }

    /// Every widget back at its default place, all shown.
    pub fn reset_layout(&mut self, cx: &mut Context<Self>) {
        self.layout.reset();
        self.layout_changed(cx);
    }

    /// Brings a widget to the front. Stacking is not saved on its own; the next save keeps it.
    pub fn raise_widget(&mut self, kind: WidgetKind, cx: &mut Context<Self>) {
        self.layout.raise(kind);
        cx.notify();
    }

    /// A press on a widget starts a drag from the frame it has now.
    pub fn begin_widget_drag(&mut self, kind: WidgetKind, pos: Point<Pixels>) {
        self.drag_start = Some(DragStart {
            pos,
            layout: self.layout.clone(),
        });
        self.drag_kind = Some(kind);
        self.drag_target = None;
        self.drag_pos = pos;
        self.pending_move = None;
    }

    /// The widget under a workspace fraction, excluding the one being dragged.
    fn target_at(&self, kind: WidgetKind, x: f32, y: f32) -> Option<WidgetKind> {
        self.layout.widgets.iter().find_map(|placed| {
            (placed.kind != kind
                && x >= placed.frame.x
                && x <= placed.frame.x + placed.frame.w
                && y >= placed.frame.y
                && y <= placed.frame.y + placed.frame.h)
                .then_some(placed.kind)
        })
    }

    /// Moves or resizes the dragged widget to follow the pointer. A move previews its target;
    /// the layout changes once, on release.
    pub fn drag_widget(&mut self, drag: WidgetDrag, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(start), Some(bounds)) = (self.drag_start.clone(), self.workspace_bounds.get())
        else {
            return;
        };
        let width = f32::from(bounds.size.width).max(1.);
        let height = f32::from(bounds.size.height).max(1.);
        let dx = f32::from(pos.x - start.pos.x) / width;
        let dy = f32::from(pos.y - start.pos.y) / height;
        self.drag_pos = pos;
        match drag.grip {
            Grip::Move => {
                let x = f32::from(pos.x - bounds.origin.x) / width;
                let y = f32::from(pos.y - bounds.origin.y) / height;
                self.drag_target = self.drag_kind.and_then(|kind| self.target_at(kind, x, y));
                self.pending_move = Some(timberstat_core::layout_resize::move_widget(
                    &start.layout,
                    drag.kind,
                    x,
                    y,
                ));
            }
            Grip::Resize(edges) => {
                self.drag_target = None;
                self.pending_move = None;
                self.layout = timberstat_core::layout_resize::resize_widget(
                    &start.layout,
                    drag.kind,
                    edges,
                    dx,
                    dy,
                    MIN_WIDTH_PX / width,
                    MIN_HEIGHT_PX / height,
                );
                self.layout_dirty = true;
            }
        }
        cx.notify();
    }

    /// The pointer was released: a move commits its previewed swap once, then the layout is saved.
    pub fn finish_widget_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(layout) = self.pending_move.take() {
            self.layout = layout;
            self.layout_dirty = true;
        }
        self.drag_start = None;
        self.drag_kind = None;
        self.drag_target = None;
        if self.layout_dirty {
            self.save_layout(cx);
        }
        cx.notify();
    }

    fn layout_changed(&mut self, cx: &mut Context<Self>) {
        self.layout_dirty = true;
        self.save_layout(cx);
        cx.notify();
    }
}

/// The workspace: every shown widget at its frame, in stacking order, inside one area that
/// measures itself so drags can turn pixels into fractions of the window.
pub(super) fn area(
    shell: &Shell,
    p: Palette,
    handle: Entity<Shell>,
    treemap_slot: super::treemap::Slot,
    cx: &App,
) -> Stateful<Div> {
    let bounds_cell = shell.workspace_bounds.clone();
    let drag_handle = handle.clone();
    let release_handle = handle.clone();
    let mut area = div()
        .id("workspace")
        .relative()
        .size_full()
        .overflow_hidden()
        .child(
            canvas(
                move |bounds, _, _| bounds_cell.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        // Fires for every move during a widget drag, wherever the pointer is.
        .on_drag_move::<WidgetDrag>(move |event: &DragMoveEvent<WidgetDrag>, _, cx| {
            let drag = *event.drag(cx);
            let pos = event.event.position;
            drag_handle.update(cx, |shell, cx| shell.drag_widget(drag, pos, cx));
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            release_handle.update(cx, |shell, cx| shell.finish_widget_drag(cx));
        });

    if shell.layout.widgets.is_empty() {
        area = area.child(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(empty_state::no_widgets(handle.clone())),
        );
    }
    for placed in &shell.layout.widgets {
        area = area.child(card(
            shell,
            placed.kind,
            placed.frame,
            p,
            handle.clone(),
            treemap_slot.clone(),
            cx,
        ));
    }
    area.children(drag_preview(shell, p))
}

/// The card shown under the pointer while a widget move is being previewed.
fn drag_preview(shell: &Shell, p: Palette) -> Option<Div> {
    let kind = shell.drag_kind?;
    let bounds = shell.workspace_bounds.get()?;
    let local = shell.drag_pos - bounds.origin;
    let (width, height) = (180., 92.);
    let x = (f32::from(local.x) + 14.).clamp(0., (f32::from(bounds.size.width) - width).max(0.));
    let y = (f32::from(local.y) + 14.).clamp(0., (f32::from(bounds.size.height) - height).max(0.));
    let target = shell.drag_target.map_or_else(
        || "Drop on a widget to swap".to_string(),
        |kind| format!("Swap with {}", kind.title()),
    );
    Some(
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(p.focus)
            .bg(p.surface)
            .shadow_md()
            .v_flex()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(kind.title()),
            )
            .child(div().text_xs().text_color(p.muted_foreground).child(target)),
    )
}

/// One widget: header, body, and the grips around it.
fn card(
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
        .on_drag(
            WidgetDrag {
                kind,
                grip: Grip::Move,
            },
            |_, _, _, cx| cx.new(|_| DragPreview),
        )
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
        .rounded_md()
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

/// The × in a header. It hides the widget; View shows it again.
fn close_control(kind: WidgetKind, p: Palette, handle: Entity<Shell>) -> Stateful<Div> {
    div()
        .id(format!("widget-close-{}", kind.name()))
        .flex_shrink_0()
        .px_1()
        .rounded_sm()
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

/// Space between neighbouring widgets, in pixels.
const WIDGET_GAP: f32 = 2.0;
