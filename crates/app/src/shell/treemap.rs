//! Treemap in the WizTree style: each folder is a box holding its children, sized by the
//! chosen basis. One canvas paints every tile (see `treemap/paint.rs`). Click selects a tile,
//! double-click enters a folder, right-click opens the tile menu, and hover highlights a
//! tile and shows its name, size and share. A search dims everything but matches.
//!
//! The nested layout is cached in a slot that lives across frames. It is rebuilt only when
//! the tree, the focused folder, the size basis, the partition algorithm, the nesting depth or
//! the board's aspect changes; hover and search redraws reuse it.

mod color;
mod paint;

use std::{cell::Cell, cell::RefCell, rc::Rc, sync::Arc};

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;
use timberstat_filesystem::{FileTree, NodeId};

use super::{
    Shell,
    live::{self, LiveTween},
    views::graph_header,
    widgets::*,
};
use crate::{
    explore::Basis,
    partition::Algorithm,
    search::Query,
    tiles::{self, Limits, Tile},
};

/// Height the graph header and the gap under it take above a graph, in pixels.
pub(super) const CRUMB_PX: f32 = 40.;
/// Height of a folder's name strip, in pixels.
const HEADER_PX: f32 = 18.;
/// Opacity of tiles and arcs that are not part of a search match.
pub const DIMMED: f32 = 0.25;

/// How the treemap and sunburst draw: the size basis, the search, the selection and whether
/// hover tooltips show.
pub struct Look<'a> {
    pub basis: Basis,
    pub query: &'a Query,
    pub selected: Option<NodeId>,
    pub tooltips: bool,
    /// The room inside the widget body; the graph sizes itself to fit it.
    pub room: super::widget_bodies::Room,
    /// How the nested tiles are laid out inside each folder.
    pub algorithm: Algorithm,
    /// Tween access while a walk's snapshots are on screen. `None` for a finished scan.
    pub live: Option<LiveTween<'a>>,
    /// The widget drawing this graph. Keys the header's buttons and names the CSV export.
    pub kind: WidgetKind,
    /// Rings the sunburst draws, from the config and the zoom step.
    pub rings: u32,
    /// Levels of folders the treemap nests, from the config and the zoom step.
    pub depth: u32,
    /// The zoom step the user is at, shown in the graph header.
    pub zoom: i32,
    /// Keyboard focus handles for the items drawn, and the app context that creates them.
    pub items: &'a super::item_focus::ItemFocus,
    pub cx: &'a App,
    /// What the tile colours mean.
    pub color_mode: timberstat_core::config::ColorMode,
    /// Free bytes of the scanned drive, when the scan root is a whole drive.
    pub free: Option<u64>,
}

/// The partition each treemap-style widget lays its tiles out with.
pub(super) fn algorithm_for(kind: WidgetKind) -> Algorithm {
    match kind {
        WidgetKind::SliceDice => Algorithm::SliceDice,
        WidgetKind::BinaryTreemap => Algorithm::Binary,
        _ => Algorithm::Squarify,
    }
}

/// How far the treemap nests and how much it draws for `basis` at `depth` levels.
pub(super) fn limits(basis: Basis, algorithm: Algorithm, depth: u32) -> Limits {
    Limits {
        basis,
        depth,
        children: 60,
        min_share: 0.0008,
        algorithm,
        board: None,
    }
}

/// Wheel travel, in pixels, for one zoom step.
const WHEEL_STEP_PX: f32 = 40.;

/// Shortest side a tile is drawn with: room for a name and a size. Smaller items fold into
/// one "more" tile, so everything on the board can be read without hovering.
pub(super) const MIN_SIDE_PX: f32 = 34.;
/// Gap between a folder's edge and its contents, so each folder reads as one group.
pub(super) const PAD_PX: f32 = 3.;

/// What a layout depends on. Equal requests reuse the cached tiles.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Request {
    focus: NodeId,
    basis: Basis,
    algorithm: Algorithm,
    depth: u32,
    /// Board size in pixels, rounded to 4 px so a pixel of resize does not relayout.
    board: (u32, u32),
    /// The drive's free bytes, drawn as a tile on a drive root.
    free: Option<u64>,
}

impl Request {
    fn limits(&self) -> Limits {
        Limits {
            board: Some(tiles::Board {
                w: f64::from(self.board.0 * 4),
                h: f64::from(self.board.1 * 4),
                header: f64::from(HEADER_PX),
                pad: f64::from(PAD_PX),
                min_side: f64::from(MIN_SIDE_PX),
            }),
            min_share: 0.0,
            ..limits(self.basis, self.algorithm, self.depth)
        }
    }
}

/// State a treemap keeps between frames. Shared through `Slot`, so the render path and the
/// pointer handlers see one copy.
#[derive(Default)]
pub struct TreemapState {
    cache: Option<Cached>,
    /// The tiles drawn last frame, for pointer hit tests between frames.
    drawn: Arc<Vec<paint::Drawn>>,
    /// The tile under the pointer and the pointer's place on the board.
    hover: Option<(NodeId, Point<Pixels>)>,
    /// The board's bounds as last painted, mapping window pointer positions to the board.
    board: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Wheel travel since the last zoom step, so a trackpad's many small events add up to
    /// one step instead of jumping several folders.
    wheel: f32,
}

/// The layout the cache holds and the inputs it was built from.
struct Cached {
    tree: Arc<FileTree>,
    request: Request,
    tiles: Arc<Vec<Tile>>,
}

/// The per-widget state handle, kept by the window under a stable key.
pub type Slot = Rc<RefCell<TreemapState>>;

impl TreemapState {
    /// The tile under a window position, if the board was painted and the point lies on one.
    fn hit_at(&self, position: Point<Pixels>) -> Option<NodeId> {
        let (u, v) = self.board_point(position)?;
        paint::hit(&self.drawn, u, v).map(|index| self.drawn[index].node)
    }

    /// The pointer's place on the board as fractions of its size.
    fn board_point(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.board.get()?;
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let local = position - bounds.origin;
        Some((f32::from(local.x) / w, f32::from(local.y) / h))
    }

    /// Moves the hover to the tile under `position`. Returns whether it changed.
    fn pointer(&mut self, position: Point<Pixels>) -> bool {
        let next = self.board.get().and_then(|bounds| {
            self.hit_at(position)
                .map(|node| (node, position - bounds.origin))
        });
        if next == self.hover {
            return false;
        }
        self.hover = next;
        true
    }
}

/// The nested tiles for `focus`, reused from the slot while nothing they depend on changed.
fn cached_tiles(
    state: &mut TreemapState,
    files: &Arc<FileTree>,
    request: Request,
) -> Arc<Vec<Tile>> {
    if let Some(cached) = &state.cache
        && Arc::ptr_eq(&cached.tree, files)
        && cached.request == request
    {
        return cached.tiles.clone();
    }
    let tiles = Arc::new(tiles::nested_with_free(
        files,
        request.focus,
        1.0,
        request.limits(),
        request.free,
    ));
    state.cache = Some(Cached {
        tree: files.clone(),
        request,
        tiles: tiles.clone(),
    });
    tiles
}

/// Moves each drawn tile from the rectangle it was shown at to its new one, and greys the synthetic
/// free and not-yet-scanned slices. Rectangles are board units, so the tween is in board units too,
/// and hit tests read the shown rectangles.
fn live_drawn(
    files: &FileTree,
    drawn: Vec<paint::Drawn>,
    live: LiveTween<'_>,
    grey: Hsla,
) -> Vec<paint::Drawn> {
    let mut all = live.tweens.borrow_mut();
    all.treemap.begin_frame();
    let out: Vec<paint::Drawn> = drawn
        .into_iter()
        .map(|mut tile| {
            let target = tile.rect.map(f64::from);
            let shown = all
                .treemap
                .target(&live::key_of(files, tile.node), target, live.now);
            tile.rect = shown.map(|value| value as f32);
            if live::is_synthetic_node(files, tile.node) {
                tile.fill = grey.opacity(0.6);
                tile.shade = None;
            }
            tile
        })
        .collect();
    all.treemap.end_frame();
    out
}

pub fn treemap_page(
    files: &Arc<FileTree>,
    focus: NodeId,
    handle: Entity<Shell>,
    p: Palette,
    look: Look<'_>,
    slot: &Slot,
) -> Div {
    let room = look.room;
    // The graph header and gap take the top; the board gets the rest of the widget.
    let board_h = (room.h - CRUMB_PX).max(40.0);
    let (tiles, hover) = {
        let mut state = slot.borrow_mut();
        let request = Request {
            focus,
            basis: look.basis,
            algorithm: look.algorithm,
            depth: look.depth,
            board: (
                (room.w.max(40.) / 4.).round() as u32,
                (board_h / 4.).round() as u32,
            ),
            free: look.free.filter(|_| focus == NodeId::ROOT),
        };
        let tiles = cached_tiles(&mut state, files, request);
        (tiles, state.hover)
    };
    let header_u = (HEADER_PX / board_h).clamp(0.0, 1.0);
    let flat = paint::flatten(
        &tiles,
        &paint::Ctx {
            p,
            query: look.query,
            selected: look.selected,
            hovered: hover.map(|(node, _)| node),
            header_u,
            pad_u: (PAD_PX / room.w.max(40.), PAD_PX / board_h),
            scheme: color::scheme(),
            dimmed: DIMMED,
            mode: look.color_mode,
            tree: files,
            now: paint::now_secs(),
        },
    );
    let drawn = Arc::new(match look.live {
        Some(live) => live_drawn(files, flat, live, p.muted_foreground),
        None => flat,
    });
    slot.borrow_mut().drawn = drawn.clone();

    let board_cell = slot.borrow().board.clone();
    let tip = hover.filter(|_| look.tooltips).and_then(|(node, at)| {
        drawn
            .iter()
            .rfind(|tile| tile.node == node)
            .map(|tile| (tile.tip.clone(), at))
    });

    // Keyboard: Tab reaches the board; arrows step through the focused folder's items,
    // Enter opens a folder, Space selects; Backspace goes up through the global keymap. The spoken label names the item.
    let key_focus = look
        .items
        .handle(focus, super::item_focus::Item::Tile, look.cx);
    let spoken = match look.selected.and_then(|node| files.node(node)) {
        Some(entry) => format!("Treemap. Selected: {}", entry.name().to_string_lossy()),
        None => "Treemap. Use the arrow keys to move between items.".to_string(),
    };
    let key_handle = handle.clone();
    let focus_ring = p.focus;
    let mut board = div()
        .id("treemap-board")
        .track_focus(&key_focus)
        .tab_stop(true)
        .role(Role::Group)
        .aria_label(spoken)
        .focus(move |style| style.border_2().border_color(focus_ring))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let key = event.keystroke.key.clone();
            let handled = key_handle.update(cx, |shell, cx| shell.treemap_key(&key, cx));
            if handled {
                cx.stop_propagation();
            }
        })
        .relative()
        .w_full()
        .h(px(board_h))
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    board_cell.set(Some(bounds));
                    paint::paint(bounds, &drawn, window, cx)
                },
            )
            .absolute()
            .size_full(),
        )
        // Wheel up: into the top folder under the pointer. Wheel down: up one folder.
        .on_scroll({
            let slot = slot.clone();
            let handle = handle.clone();
            move |event: &ScrollEvent, window, cx| {
                let dy = f32::from(event.delta.pixel_delta(window.line_height()).y);
                let step = {
                    let mut state = slot.borrow_mut();
                    state.wheel += dy;
                    if state.wheel.abs() < WHEEL_STEP_PX {
                        None
                    } else {
                        let up = state.wheel > 0.;
                        state.wheel = 0.;
                        Some((up, state.hit_at(event.position)))
                    }
                };
                match step {
                    Some((true, Some(node))) => {
                        handle.update(cx, |shell, cx| shell.zoom_into(node, cx));
                    }
                    Some((false, _)) => handle.update(cx, |shell, cx| shell.go_up(cx)),
                    _ => {}
                }
                cx.stop_propagation();
            }
        })
        .on_mouse_move({
            let slot = slot.clone();
            let handle = handle.clone();
            move |event: &MouseMoveEvent, _, cx| {
                if slot.borrow_mut().pointer(event.position) {
                    handle.update(cx, |_, cx| cx.notify());
                }
            }
        })
        .on_hover({
            let slot = slot.clone();
            let handle = handle.clone();
            move |hovered: &bool, _, cx| {
                if !*hovered && slot.borrow().hover.is_some() {
                    slot.borrow_mut().hover = None;
                    handle.update(cx, |_, cx| cx.notify());
                }
            }
        })
        .on_click({
            let slot = slot.clone();
            let handle = handle.clone();
            move |event: &ClickEvent, _, cx| {
                let (at, count) = (event.position(), event.click_count());
                let node = slot.borrow().hit_at(at);
                if let Some(node) = node {
                    if event.modifiers().secondary(cx) {
                        handle.update(cx, |shell, cx| shell.toggle_mark(node, cx));
                    } else {
                        handle.update(cx, |shell, cx| shell.click_node(node, count, cx));
                    }
                }
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let slot = slot.clone();
            let handle = handle.clone();
            move |event: &MouseDownEvent, _, cx| {
                let at = event.position;
                let node = slot.borrow().hit_at(at);
                if let Some(node) = node {
                    handle.update(cx, |shell, cx| shell.open_menu(node, at, cx));
                }
                cx.stop_propagation();
            }
        });
    if let Some(legend) = legend(&tiles, files, look.color_mode, p) {
        board = board.child(legend);
    }
    if let Some((text, at)) = tip {
        board = board.child(tooltip(&text, at, (room.w, board_h), p));
    }
    div()
        .v_flex()
        .gap_3()
        .child(graph_header(files, focus, handle, p, look.kind, look.zoom))
        .child(board)
}

/// What the colours mean, in the board's bottom-left corner. Kind mode lists only the kinds
/// on screen; Age mode lists every step. Folder mode needs no legend.
fn legend(
    tiles: &[Tile],
    files: &FileTree,
    mode: timberstat_core::config::ColorMode,
    p: Palette,
) -> Option<Div> {
    use timberstat_core::config::ColorMode;
    let entries: Vec<(Hsla, String)> = match mode {
        ColorMode::Folder => return None,
        ColorMode::Kind => {
            let mut seen = std::collections::BTreeSet::new();
            let mut stack: Vec<&Tile> = tiles.iter().collect();
            while let Some(tile) = stack.pop() {
                if let Some(kind) = (tile.more == 0)
                    .then(|| crate::kinds::display_kind(files, tile.node))
                    .flatten()
                {
                    seen.insert(kind);
                }
                stack.extend(tile.children.iter());
            }
            seen.into_iter()
                .map(|kind| {
                    let label = if kind.is_reclaimable() {
                        format!("{} (can be rebuilt)", kind.label())
                    } else {
                        kind.label().to_owned()
                    };
                    (paint::kind_color(kind), label)
                })
                .collect()
        }
        ColorMode::Age => crate::kinds::AGE_STEPS
            .iter()
            .enumerate()
            .map(|(step, (label, _))| (paint::age_color(step, p.focus), (*label).to_owned()))
            .collect(),
    };
    if entries.is_empty() {
        return None;
    }
    let mut row = div()
        .absolute()
        .left(px(6.))
        .bottom(px(6.))
        .max_w(relative(0.95))
        .h_flex()
        .flex_wrap()
        .gap_x_3()
        .gap_y_1()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(p.surface.opacity(0.85))
        .border_1()
        .border_color(p.border)
        .text_xs()
        .child(div().text_color(p.muted_foreground).child("T: colours"));
    for (color, label) in entries {
        row = row.child(
            div()
                .h_flex()
                .gap_1()
                .items_center()
                .child(div().size(px(9.)).rounded_sm().bg(color))
                .child(label),
        );
    }
    Some(row)
}

/// Hover card for one tile: name, size and share of its folder. Placed at the pointer's
/// place on the board, and flipped to the left near the right edge.
/// The card flips left near the right edge and above the pointer near the bottom, so the
/// board's edge never cuts it off.
fn tooltip(text: &SharedString, at: Point<Pixels>, board: (f32, f32), p: Palette) -> Div {
    const CARD_W: f32 = 240.;
    const CARD_H: f32 = 64.;
    let mut lines = text.split('\n');
    let name = lines.next().unwrap_or_default().to_string();
    let detail = lines.next().unwrap_or_default().to_string();
    let (x, y) = (f32::from(at.x), f32::from(at.y));
    let left = if x + 14. + CARD_W > board.0 {
        (x - 14. - CARD_W).max(0.)
    } else {
        x + 14.
    };
    let top = if y + 14. + CARD_H > board.1 {
        (y - 10. - CARD_H).max(0.)
    } else {
        y + 14.
    };
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .max_w(px(CARD_W))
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
        .child(div().text_xs().text_color(p.muted_foreground).child(detail))
}
