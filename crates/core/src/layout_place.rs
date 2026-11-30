//! Placing a widget on the workspace: the five drop zones, the split plane that reshuffles
//! the panes, and the keyboard route that swaps a widget with its neighbour.

use crate::layout_resize::{Axis, EPS, cross, hi, lo, move_widget, place_empty, spans_overlap};
use crate::workspace::{DropZone, Frame, Placement, WidgetKind, WorkspaceLayout};

/// The five-zone drop target under (`x`, `y`) inside `frame`, in workspace fractions.
pub fn zone_at(frame: Frame, x: f32, y: f32) -> Option<DropZone> {
    if x < frame.x || x >= frame.x + frame.w || y < frame.y || y >= frame.y + frame.h {
        return None;
    }
    let u = (x - frame.x) / frame.w;
    let v = (y - frame.y) / frame.h;
    if (1.0 / 3.0..2.0 / 3.0).contains(&u) && (1.0 / 3.0..2.0 / 3.0).contains(&v) {
        return Some(DropZone::Center);
    }
    let distances = [
        (u, DropZone::Left),
        (1.0 - u, DropZone::Right),
        (v, DropZone::Top),
        (1.0 - v, DropZone::Bottom),
    ];
    distances
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, zone)| zone)
}

/// Places `kind` beside the widget under (`x`, `y`). A side zone swaps with the widget
/// already sitting on that side, so the layout stays tiled with no gaps. Center swaps with
/// the target itself. A drop on empty space moves the widget there and settles the layout.
pub fn place_widget(base: &WorkspaceLayout, kind: WidgetKind, x: f32, y: f32) -> WorkspaceLayout {
    let Some(own) = base.frame(kind) else {
        return base.clone();
    };
    if x >= own.x && x < own.x + own.w && y >= own.y && y < own.y + own.h {
        return base.clone();
    }
    let Some(target) = base.widgets.iter().find(|placed| {
        let f = placed.frame;
        placed.kind != kind && x >= f.x && x < f.x + f.w && y >= f.y && y < f.y + f.h
    }) else {
        return place_empty(base, kind, own, x, y);
    };
    let target_kind = target.kind;
    let target = target.frame;
    let Some(zone) = zone_at(target, x, y) else {
        return base.clone();
    };
    if zone == DropZone::Center {
        return move_widget(base, kind, x, y);
    }
    // The split plane owns the reshuffle: the dragged widget's old pane collapses into its
    // sibling and the target pane splits in two, so the workspace stays tiled.
    let Some(mut tree) = crate::split_plane::SplitTree::from_placements(&base.widgets) else {
        return base.clone();
    };
    if !tree.split_pane(kind, target_kind, zone) {
        return base.clone();
    }
    let mut out = base.clone();
    out.widgets = tree.to_placements();
    out
}

/// The widget sitting immediately on `zone` of `target`, if any.
pub fn neighbour_of(
    base: &WorkspaceLayout,
    kind: WidgetKind,
    target: Frame,
    zone: DropZone,
) -> Option<Placement> {
    base.widgets
        .iter()
        .find(|placed| {
            let f = placed.frame;
            if placed.kind == kind {
                return false;
            }
            match zone {
                DropZone::Left => {
                    (hi(f, Axis::X) - target.x).abs() < EPS
                        && spans_overlap(cross(f, Axis::X), cross(target, Axis::X))
                }
                DropZone::Right => {
                    (lo(f, Axis::X) - hi(target, Axis::X)).abs() < EPS
                        && spans_overlap(cross(f, Axis::X), cross(target, Axis::X))
                }
                DropZone::Top => {
                    (hi(f, Axis::Y) - target.y).abs() < EPS
                        && spans_overlap(cross(f, Axis::Y), cross(target, Axis::Y))
                }
                DropZone::Bottom => {
                    (lo(f, Axis::Y) - hi(target, Axis::Y)).abs() < EPS
                        && spans_overlap(cross(f, Axis::Y), cross(target, Axis::Y))
                }
                DropZone::Center => false,
            }
        })
        .copied()
}

/// Swaps `kind` with the widget next to it on `zone`. This is the keyboard route to the same
/// move the pointer makes, and it keeps the layout tiled.
pub fn swap_with_neighbour(
    base: &WorkspaceLayout,
    kind: WidgetKind,
    zone: DropZone,
) -> Option<WorkspaceLayout> {
    let target = base.frame(kind)?;
    let neighbour = neighbour_of(base, kind, target, zone)?;
    let f = neighbour.frame;
    Some(move_widget(base, kind, f.x + f.w / 2.0, f.y + f.h / 2.0))
}
