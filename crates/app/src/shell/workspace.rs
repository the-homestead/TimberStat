//! The visualization workspace. Each visualization is a widget: a panel with a header to drag,
//! edges and corners to resize, and a close control. The View menu adds closed widgets back.
//! The layout itself (frames, stacking, validation) lives in `timberstat_core::workspace`; this file
//! draws it, turns pointer drags into frame changes, and saves the result off the UI thread.

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::workspace::{DropZone, Edges, WidgetKind};

use super::workspace_cards::card;
use super::{Shell, empty_state, widgets::*};

/// Smallest widget a drag may make, in pixels.
const MIN_WIDTH_PX: f32 = 180.;
const MIN_HEIGHT_PX: f32 = 120.;
/// Height of a widget's header bar.
pub(super) const HEADER_PX: f32 = 28.;
/// Thickness of an edge grip, and the side of a corner grip.
pub(super) const EDGE_PX: f32 = 6.;
pub(super) const CORNER_PX: f32 = 12.;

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
pub(super) struct DragPreview;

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

    /// Adds a hidden widget, choosing a sensible visible one when the workspace is empty.
    /// Used by the Add Widget menu item; the workspace should never stay blank by accident.
    pub fn add_widget(&mut self, cx: &mut Context<Self>) {
        let kind = WidgetKind::ALL
            .into_iter()
            .find(|kind| !self.layout.is_shown(*kind))
            .unwrap_or(WidgetKind::Tree);
        self.layout.show(kind);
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

    /// Remembers the current layout so it can be restored by undo.
    pub fn push_layout_undo(&mut self) {
        self.layout_undo.push(self.layout.clone());
        if self.layout_undo.len() > 50 {
            self.layout_undo.remove(0);
        }
    }

    /// Puts the layout back to its state before the last change.
    pub fn undo_layout(&mut self, cx: &mut Context<Self>) {
        let Some(previous) = self.layout_undo.pop() else {
            return;
        };
        self.layout = previous;
        self.layout_dirty = true;
        self.save_layout(cx);
        cx.notify();
    }

    /// Moves a widget with the keyboard: it swaps with the neighbour on that side.
    pub fn move_widget_with_key(
        &mut self,
        kind: WidgetKind,
        zone: DropZone,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(next) =
            timberstat_core::layout_resize::swap_with_neighbour(&self.layout, kind, zone)
        else {
            return false;
        };
        self.push_layout_undo();
        self.layout = next;
        self.layout_dirty = true;
        self.save_layout(cx);
        cx.notify();
        true
    }

    /// The widget the drag preview is showing, if a drag is really in progress.
    pub(super) fn drag_preview_visible(&self) -> Option<WidgetKind> {
        if !self.drag_moved {
            return None;
        }
        self.drag_kind
    }

    /// A press on a widget starts a drag from the frame it has now.
    pub fn begin_widget_drag(&mut self, kind: WidgetKind, pos: Point<Pixels>) {
        self.drag_start = Some(DragStart {
            pos,
            layout: self.layout.clone(),
        });
        self.drag_kind = Some(kind);
        self.drag_target = None;
        self.drag_zone = None;
        self.drag_pos = pos;
        self.drag_moved = false;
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
        // A press that never moves is a click, not a drag: no preview, no drop zones.
        if (f32::from(pos.x - start.pos.x).abs() >= 3.
            || f32::from(pos.y - start.pos.y).abs() >= 3.)
            && !self.drag_moved
        {
            self.drag_moved = true;
            self.push_layout_undo();
        }
        self.drag_pos = pos;
        match drag.grip {
            Grip::Move => {
                let x = f32::from(pos.x - bounds.origin.x) / width;
                let y = f32::from(pos.y - bounds.origin.y) / height;
                let target = self.drag_kind.and_then(|kind| self.target_at(kind, x, y));
                self.drag_zone = target
                    .and_then(|kind| self.layout.frame(kind))
                    .and_then(|frame| timberstat_core::layout_resize::zone_at(frame, x, y));
                self.drag_target = target;
                self.pending_move = Some(timberstat_core::layout_resize::place_widget(
                    &start.layout,
                    drag.kind,
                    x,
                    y,
                ));
            }
            Grip::Resize(edges) => {
                self.drag_target = None;
                self.drag_zone = None;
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
        self.drag_zone = None;
        self.drag_moved = false;
        if self.layout_dirty {
            self.save_layout(cx);
        }
        cx.notify();
    }

    fn layout_changed(&mut self, cx: &mut Context<Self>) {
        self.push_layout_undo();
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
    let release_out_handle = handle.clone();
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
        })
        // A drag can end outside the workspace — over the menu bar or outside the window.
        // Without this the drag state survives, and the preview card stays on screen.
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            release_out_handle.update(cx, |shell, cx| shell.finish_widget_drag(cx));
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
    let kind = shell.drag_preview_visible()?;
    let bounds = shell.workspace_bounds.get()?;
    let local = shell.drag_pos - bounds.origin;
    let (width, height) = (150., 68.);
    let x = (f32::from(local.x) + 14.).clamp(0., (f32::from(bounds.size.width) - width).max(0.));
    let y = (f32::from(local.y) + 14.).clamp(0., (f32::from(bounds.size.height) - height).max(0.));
    let target = match (shell.drag_target, shell.drag_zone) {
        (Some(kind), Some(zone)) if zone != DropZone::Center => {
            format!("Place {} of {}", zone.label(), kind.title())
        }
        (Some(kind), _) => format!("Swap with {}", kind.title()),
        _ => "Drop on a widget to place".to_string(),
    };
    Some(
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .p_2()
            .rounded(p.radius)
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

/// Space between neighbouring widgets, in pixels.
pub(super) const WIDGET_GAP: f32 = 2.0;

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
