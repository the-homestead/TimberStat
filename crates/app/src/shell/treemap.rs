//! Treemap in the WizTree style: each folder is a box holding its children, sized by the
//! chosen basis. One canvas paints every tile (see `treemap/paint.rs`). Click selects a tile,
//! double-click enters a folder, right-click opens the tile menu, and hover highlights a
//! tile and shows its name, size and share. A search dims everything but matches.
//!
//! The nested layout is cached in a slot that lives across frames. It is rebuilt only when
//! the tree, the focused folder, the size basis, the partition algorithm, the nesting depth or
//! the board's aspect changes; hover and search redraws reuse it.

pub(super) mod color;
mod paint;

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::{
    config::{ColorMode, LegendPosition},
    workspace::WidgetKind,
};
use timberstat_filesystem::{EntryKind, FileTree, NodeId};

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
/// Height a header or footer color key is assumed to take before it was first measured.
const LEGEND_ROW_PX: f32 = 26.;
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
    /// The zoom step the user is at, shown in the graph header.
    pub zoom: i32,
    /// Keyboard focus handles for the items drawn, and the app context that creates them.
    pub items: &'a super::item_focus::ItemFocus,
    pub cx: &'a App,
    /// What the tile colors mean.
    pub color_mode: timberstat_core::config::ColorMode,
    /// Where the color key is drawn.
    pub legend: LegendPosition,
    /// The palette and kind colors the user chose, resolved for drawing.
    pub scheme: &'a color::Scheme,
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

/// Tiles narrower or shorter than this are specks and are not drawn. Everything else is,
/// down to single files, like WizTree.
pub(super) const MIN_PX: f32 = 2.;
/// The treemap draws every level down to files; the depth setting is for the sunburst.
const FULL_DEPTH: u32 = 64;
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
                min_px: f64::from(MIN_PX),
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
    /// The tallest header or footer color key measured for each layout. Only growing keeps the
    /// board from flickering when a resize changes which kinds are on screen.
    legend_heights: HashMap<LegendKey, f32>,
}

/// Widget, room width, focused folder and color mode: what a color key's height depends on.
type LegendKey = (WidgetKind, u32, NodeId, ColorMode);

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

/// Moves each drawn tile from the rectangle it was shown at to its new one, and grays the synthetic
/// free and not-yet-scanned slices. Rectangles are board units, so the tween is in board units too,
/// and hit tests read the shown rectangles.
fn live_drawn(
    files: &FileTree,
    drawn: Vec<paint::Drawn>,
    live: LiveTween<'_>,
    gray: Hsla,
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
                tile.fill = gray.opacity(0.6);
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
    // A header or footer key takes its own strip, unless this color mode has no key.
    let strip = matches!(look.legend, LegendPosition::Header | LegendPosition::Footer)
        && look.color_mode != ColorMode::Folder;
    let legend_key = (look.kind, room.w.max(0.0) as u32, focus, look.color_mode);
    let legend_h = if strip {
        let measured = slot.borrow().legend_heights.get(&legend_key).copied();
        measured.unwrap_or(LEGEND_ROW_PX)
    } else {
        0.0
    };
    // The graph header and gap take the top; the board gets the rest of the widget.
    let board_h = (room.h - CRUMB_PX - legend_h).max(40.0);
    let (tiles, hover) = {
        let mut state = slot.borrow_mut();
        let request = Request {
            focus,
            basis: look.basis,
            algorithm: look.algorithm,
            depth: FULL_DEPTH,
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
            board_px: (room.w.max(40.), board_h),
            algorithm: look.algorithm,
            scheme: look.scheme,
            dimmed: DIMMED,
            mode: look.color_mode,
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
            .and_then(|tile| Some((tile.tip.clone()?, at)))
    });

    // Keyboard: Tab reaches the board; arrows step through the focused folder's items,
    // Enter opens a folder, Space selects; Backspace goes up through the global keymap. The
    // spoken label names the folder and the item the keyboard has reached.
    let key_focus = look
        .items
        .handle(focus, super::item_focus::Item::Tile, look.cx);
    let folder = files.node(focus);
    let folder_name = files
        .name(focus)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "this folder".to_owned());
    let folder_bytes = folder.map_or(0, |node| node.logical_size());
    let reached_entry = look.selected.and_then(|node| files.node(node));
    let reached_name = look
        .selected
        .and_then(|node| files.name(node))
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let reached = reached_entry.map(|entry| crate::a11y::Reached {
        name: &reached_name,
        is_dir: entry.kind() == EntryKind::Directory,
        bytes: entry.logical_size(),
    });
    let spoken = crate::a11y::treemap_label(
        &folder_name,
        folder_bytes,
        files.children(focus).count(),
        reached,
    );
    let key_handle = handle.clone();
    let focus_ring = p.focus;
    // The side the color key is attached to is square; the other corners stay rounded.
    let keyed = |side| look.legend == side && look.color_mode != ColorMode::Folder;
    let radius = |attached: bool| if attached { px(0.) } else { p.radius_lg };
    let top_radius = radius(keyed(LegendPosition::Header));
    let bottom_radius = radius(keyed(LegendPosition::Footer));
    // The tiles sit inside the 1px border, so their curve is that much tighter.
    let inner = |radius: Pixels| (radius - px(1.)).max(px(0.));
    let tile_corners = Corners {
        top_left: inner(top_radius),
        top_right: inner(top_radius),
        bottom_right: inner(bottom_radius),
        bottom_left: inner(bottom_radius),
    };
    let mut board = div()
        .id("treemap-board")
        .debug_selector(|| "treemap-board".into())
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
        .flex_1()
        .min_h(px(40.))
        .rounded_tl(top_radius)
        .rounded_tr(top_radius)
        .rounded_bl(bottom_radius)
        .rounded_br(bottom_radius)
        .overflow_hidden()
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    board_cell.set(Some(bounds));
                    paint::paint(bounds, tile_corners, &drawn, window, cx)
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
    let mut key = match look.legend {
        LegendPosition::Hidden => None,
        _ => legend(&tiles, look.color_mode, look.scheme, p),
    };
    if look.legend == LegendPosition::Floating
        && let Some(floating) = key.take()
    {
        board = board.child(
            floating
                .absolute()
                .left(px(6.))
                .bottom(px(6.))
                .max_w(relative(0.95))
                .bg(p.surface.opacity(0.85)),
        );
    }
    // The strip takes the map's width and drops the edge they share.
    let strip = key.map(|key| {
        let key = key.w_full().rounded(px(0.));
        let key = match look.legend {
            LegendPosition::Header => key
                .border_b_0()
                .rounded_tl(p.radius_lg)
                .rounded_tr(p.radius_lg),
            _ => key
                .border_t_0()
                .rounded_bl(p.radius_lg)
                .rounded_br(p.radius_lg),
        };
        measured(key, slot, legend_key, handle.clone())
    });
    let (above, below) = match look.legend {
        LegendPosition::Header => (strip, None),
        _ => (None, strip),
    };
    // The hover is kept relative to the board; the card needs the window position.
    let board_origin = slot.borrow().board.get().map(|bounds| bounds.origin);
    if let (Some((text, at)), Some(origin)) = (tip, board_origin) {
        board = board.child(tooltip(&text, origin + at, p));
    }
    div()
        .v_flex()
        .h_full()
        .gap_3()
        .child(graph_header(files, focus, handle, p, look.kind, look.zoom))
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_h_0()
                .children(above)
                .child(board)
                .children(below),
        )
}

/// `key` with its painted height recorded in the slot, redrawing once when it grew past what the
/// board was sized for.
fn measured(key: Div, slot: &Slot, legend_key: LegendKey, handle: Entity<Shell>) -> Div {
    let slot = slot.clone();
    key.debug_selector(|| "treemap-key".into())
        .relative()
        .child(
            canvas(
                move |bounds, _, cx| {
                    let height = f32::from(bounds.size.height) + 1.;
                    let mut state = slot.borrow_mut();
                    let known = state.legend_heights.get(&legend_key).copied();
                    if height > known.unwrap_or(0.0) {
                        state.legend_heights.insert(legend_key, height);
                        if height > known.unwrap_or(LEGEND_ROW_PX) {
                            let handle = handle.clone();
                            cx.defer(move |cx| handle.update(cx, |_, cx| cx.notify()));
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
}

/// What the colors mean, as a wrapping row the caller places. Kind mode lists only the kinds
/// on screen; Age mode lists every step. Folder mode needs no legend.
fn legend(
    tiles: &[Tile],
    mode: timberstat_core::config::ColorMode,
    scheme: &color::Scheme,
    p: Palette,
) -> Option<Div> {
    let entries: Vec<(Hsla, String)> = match mode {
        ColorMode::Folder => return None,
        ColorMode::Kind => {
            let mut seen = std::collections::BTreeSet::new();
            let mut stack: Vec<&Tile> = tiles.iter().collect();
            while let Some(tile) = stack.pop() {
                if let Some(kind) = tile.kind {
                    seen.insert(kind);
                }
                stack.extend(tile.children.iter());
            }
            seen.into_iter()
                .map(|kind| {
                    let label = if kind.is_reclaimable() {
                        format!("{} (reclaimable)", kind.label())
                    } else {
                        kind.label().to_owned()
                    };
                    (scheme.kind(kind), label)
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
    let title = match mode {
        ColorMode::Age => ColorMode::Age.label(),
        _ => ColorMode::Kind.label(),
    };
    let mut row = div()
        .flex_shrink_0()
        .h_flex()
        .flex_wrap()
        .gap_x_3()
        .gap_y_1()
        .px_2()
        .py_1()
        .rounded(p.radius)
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .text_xs()
        .child(div().text_color(p.muted_foreground).child(title));
    for (color, label) in entries {
        row = row.child(
            div()
                .h_flex()
                .gap_1()
                .items_center()
                .child(div().size(px(9.)).rounded(p.radius_sm).bg(color))
                .child(label),
        );
    }
    Some(row)
}

/// Hover card for one tile at `at`, a window position: name, size and share of its folder.
/// See [`super::widgets::floating_card`].
fn tooltip(text: &SharedString, at: Point<Pixels>, p: Palette) -> Deferred {
    let mut lines = text.split('\n');
    let name = lines.next().unwrap_or_default().to_string();
    let detail: Vec<String> = lines.map(str::to_string).collect();
    super::widgets::floating_card(at, super::widgets::hover_card_body(name, detail, p))
}
