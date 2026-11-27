//! Sunburst: folders as rings, each item's arc sized by its logical size. Hover an arc
//! for its name and size; click a folder to move into it.

use std::{
    cell::Cell,
    f32::consts::{FRAC_PI_2, TAU},
    rc::Rc,
};

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;
use timberstat_filesystem::{EntryKind, FileTree, NodeId};

use super::{
    Shell, live,
    views::{Item, graph_header, legend, slot_color},
    widgets::*,
};
use crate::{
    explore::{self, Basis},
    layout,
    scan::format_bytes,
};

const SUNBURST_TOP: usize = 16;
const SUNBURST_CHILDREN: usize = 24;
/// Smallest sunburst arc drawn, as a fraction of a full turn (about 0.7 degrees).
const SUNBURST_MIN_SPAN: f64 = 0.002;

/// One sunburst arc with its colour already chosen, ready to paint.
struct DrawnArc {
    start: f32,
    end: f32,
    depth: u32,
    color: Hsla,
}

/// The arcs the sunburst draws for `focus`: one per visible item, ring by ring, `rings` deep.
pub fn sunburst_arcs(
    files: &FileTree,
    focus: NodeId,
    basis: Basis,
    rings: u32,
) -> Vec<layout::Arc<NodeId>> {
    let top = explore::sized_children(files, focus, SUNBURST_TOP, basis);
    let children_of =
        |node: &NodeId| explore::sized_children(files, *node, SUNBURST_CHILDREN, basis);
    layout::sunburst(&top, rings, SUNBURST_MIN_SPAN, &children_of)
}

/// The item whose arc lies under `position`, on a disc painted in `bounds`.
pub fn sunburst_hit(
    arcs: &[layout::Arc<NodeId>],
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
    rings: u32,
) -> Option<NodeId> {
    let (outer, hole, band) = sunburst_geometry(bounds, rings);
    let dx = f32::from(position.x) - f32::from(bounds.center().x);
    let dy = f32::from(position.y) - f32::from(bounds.center().y);
    let radius = dx.hypot(dy);
    if radius < hole || radius > outer {
        return None;
    }
    let depth = (((radius - hole) / band).floor() as u32 + 1).min(rings);
    // Same convention as paint_sunburst: angle from 12 o'clock, clockwise, as a fraction of a turn.
    let fraction = ((dy.atan2(dx) + FRAC_PI_2) / TAU).rem_euclid(1.0);
    arcs.iter()
        .find(|arc| arc.depth == depth && fraction >= arc.start as f32 && fraction < arc.end as f32)
        .map(|arc| arc.item)
}

/// Centre hole radius, the outer radius, and the width of one ring, in pixels.
fn sunburst_geometry(bounds: Bounds<Pixels>, rings: u32) -> (f32, f32, f32) {
    let outer = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5;
    let hole = outer * 0.36;
    let band = (outer - hole) / rings as f32;
    (outer, hole, band)
}

/// Sunburst: rings for the focused folder's children, grandchildren, and so on. `hover` is
/// the arc under the pointer and the pointer's place on the disc, which positions its tooltip.
pub fn sunburst_page(
    files: &FileTree,
    focus: NodeId,
    handle: Entity<Shell>,
    p: Palette,
    look: super::treemap::Look<'_>,
    hover: Option<(NodeId, Point<Pixels>)>,
    bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>>,
) -> Div {
    let room = look.room;
    let basis = look.basis;
    let levels = look.rings;
    let arcs = sunburst_arcs(files, focus, basis, levels);
    // While a walk runs, each arc moves from the span it was shown at to its new span.
    let spans = look
        .live
        .map(|live| live::sunburst_spans(files, &arcs, live));
    let drawn: Vec<DrawnArc> = arcs
        .iter()
        .enumerate()
        .map(|(index, arc)| {
            let (start, end) = spans
                .as_ref()
                .map_or((arc.start, arc.end), |spans| spans[index]);
            // The free and not-yet-scanned slices of a live walk are grey.
            let base = if live::is_synthetic_node(files, arc.item) {
                p.muted_foreground
            } else {
                // Deeper rings fade so the top level reads first.
                p.chart[arc.slot % p.chart.len()].opacity(1.0 - 0.15 * (arc.depth - 1) as f32)
            };
            // With a search active, arcs that do not match are faded back.
            let dim = look.query.is_active() && !look.query.shows(arc.item);
            DrawnArc {
                start: start as f32,
                end: end as f32,
                depth: arc.depth,
                color: if dim {
                    base.opacity(super::treemap::DIMMED)
                } else {
                    base
                },
            }
        })
        .collect();
    let focus_total = explore::bytes_of(files, focus, basis);

    // The disc takes the height under the breadcrumb, and at most about half the width so the
    // legend keeps room beside it.
    let below = (room.h - super::treemap::CRUMB_PX).max(0.0);
    let side = px(below.min(room.w * 0.55).max(60.0));
    let legend_rows = super::views::legend_rows(below);
    let rings = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // Remember where the disc is on screen, so pointer positions can be mapped to arcs.
            bounds_cell.set(Some(bounds));
            paint_sunburst(bounds, &drawn, window, levels)
        },
    );
    let (focus_name, focus_bytes) = files
        .node(focus)
        .map(|node| {
            (
                node.name().to_string_lossy().into_owned(),
                explore::bytes_of(files, focus, basis),
            )
        })
        .unwrap_or_default();
    let centre = div()
        .absolute()
        .size_full()
        .v_flex()
        .items_center()
        .justify_center()
        .gap_1()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(focus_name))
        .child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child(format_bytes(focus_bytes)),
        );
    let mut disc = div()
        .id("sunburst-disc")
        .relative()
        .w(side)
        .h(side)
        .flex_shrink_0()
        .child(rings.absolute().size_full())
        .child(centre)
        .on_mouse_move({
            let handle = handle.clone();
            move |event: &MouseMoveEvent, _, cx| {
                handle.update(cx, |shell, cx| shell.sunburst_pointer(event.position, cx));
            }
        })
        .on_hover({
            let handle = handle.clone();
            move |hovered: &bool, _, cx| {
                if !*hovered {
                    handle.update(cx, |shell, cx| shell.sunburst_leave(cx));
                }
            }
        })
        .on_click({
            let handle = handle.clone();
            move |event: &ClickEvent, _, cx| {
                let (at, count) = (event.position(), event.click_count());
                handle.update(cx, |shell, cx| shell.sunburst_click(at, count, cx));
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let handle = handle.clone();
            move |event: &MouseDownEvent, _, cx| {
                let at = event.position;
                handle.update(cx, |shell, cx| shell.sunburst_menu(at, cx));
            }
        });
    if let Some((node, at)) = hover
        && let Some(tip) = sunburst_tip(files, node, focus_total, basis, at, p)
    {
        disc = disc.child(tip);
    }

    let items: Vec<Item> = explore::children(files, focus, basis)
        .into_iter()
        .filter(|child| child.bytes > 0)
        .take(SUNBURST_TOP)
        .enumerate()
        .map(|(index, child)| Item {
            name: child.name,
            bytes: child.bytes,
            node: child.is_dir.then_some(child.node),
            color: slot_color(index, false, p),
        })
        .collect();
    let total: u64 = items.iter().map(|item| item.bytes).sum();

    div()
        .v_flex()
        .gap_3()
        .child(graph_header(
            files,
            focus,
            handle.clone(),
            p,
            WidgetKind::Sunburst,
            look.zoom,
        ))
        .child(
            div()
                .h_flex()
                .gap_6()
                .items_start()
                .child(disc)
                .child(legend(
                    items,
                    total,
                    legend_rows,
                    p,
                    handle,
                    Some((look.items, look.cx)),
                )),
        )
}

/// Hover card for one sunburst arc: name, size, share of the focused folder, and kind.
fn sunburst_tip(
    files: &FileTree,
    node: NodeId,
    focus_total: u64,
    basis: Basis,
    at: Point<Pixels>,
    p: Palette,
) -> Option<Div> {
    let entry = files.node(node)?;
    let is_dir = entry.kind() == EntryKind::Directory;
    let bytes = explore::bytes_of(files, node, basis);
    let share = if focus_total > 0 {
        bytes as f64 * 100.0 / focus_total as f64
    } else {
        0.0
    };
    let name = entry.name().to_string_lossy().into_owned();
    let kind = if is_dir { "Folder" } else { "File" };
    // Flip the card to the left of the pointer near the right edge, so it stays on the disc.
    let left = if at.x > px(260.) {
        at.x - px(200.)
    } else {
        at.x + px(14.)
    };
    Some(
        div()
            .absolute()
            .left(left)
            .top(at.y + px(14.))
            .v_flex()
            .gap_1()
            .p_2()
            .min_w(px(180.))
            .rounded_md()
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(format!(
                        "{}  ·  {share:.1}% of this folder",
                        format_bytes(bytes)
                    )),
            )
            .child(div().text_xs().text_color(p.muted_foreground).child(kind)),
    )
}

/// Paints the rings. Each arc is an annular sector: outer arc out, inner arc back.
fn paint_sunburst(bounds: Bounds<Pixels>, arcs: &[DrawnArc], window: &mut Window, rings: u32) {
    let cx = f32::from(bounds.center().x);
    let cy = f32::from(bounds.center().y);
    let (_, hole, band) = sunburst_geometry(bounds, rings);
    let at = |radius: f32, angle: f32| {
        point(px(cx + radius * angle.cos()), px(cy + radius * angle.sin()))
    };
    for arc in arcs {
        let r_inner = hole + band * (arc.depth - 1) as f32;
        let r_outer = r_inner + band;
        // Angles start at 12 o'clock and run clockwise, which is increasing angle on screen.
        let sweep = (arc.end - arc.start).min(0.9999);
        let a0 = -FRAC_PI_2 + arc.start * TAU;
        let a1 = a0 + sweep * TAU;
        let large = sweep > 0.5;

        let mut path = PathBuilder::fill();
        path.move_to(at(r_outer, a0));
        path.arc_to(
            point(px(r_outer), px(r_outer)),
            px(0.),
            large,
            true,
            at(r_outer, a1),
        );
        path.line_to(at(r_inner, a1));
        path.arc_to(
            point(px(r_inner), px(r_inner)),
            px(0.),
            large,
            false,
            at(r_inner, a0),
        );
        path.close();
        if let Ok(built) = path.build() {
            window.paint_path(built, arc.color);
        }
    }
}
