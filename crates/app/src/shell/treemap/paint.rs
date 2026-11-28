//! Treemap painting. One canvas paints every tile, so the board costs one GPUI element rather
//! than one per rectangle. `flatten` turns the cached nested tiles into board-relative
//! rectangles; `paint` and the hit test both read that same list.

use gpui_kit::*;
use timberstat_filesystem::NodeId;

use super::{super::widgets::Palette, LABEL_SHARE, color};
use crate::{scan::format_bytes, search::Query, tiles::Tile};

/// One drawn tile, in board units: `rect` is `[x, y, w, h]` with the whole board at 0..1.
pub struct Drawn {
    pub node: NodeId,
    pub rect: [f32; 4],
    pub fill: Hsla,
    pub border: Hsla,
    pub border_px: f32,
    /// A folder's name strip: its height in board units and its colour.
    pub header: Option<(f32, Hsla)>,
    pub ink: Hsla,
    pub label: Option<SharedString>,
    pub tip: SharedString,
}

/// What `flatten` needs besides the tiles.
pub struct Ctx<'a> {
    pub p: Palette,
    pub query: &'a Query,
    pub selected: Option<NodeId>,
    pub hovered: Option<NodeId>,
    /// The name strip's height as a fraction of the board height.
    pub header_u: f32,
    pub scheme: &'a color::Scheme,
    pub dimmed: f32,
    /// What the colours mean, and what that needs: the tree and the time now.
    pub mode: timberstat_core::config::ColorMode,
    pub tree: &'a timberstat_filesystem::FileTree,
    pub now: i64,
}

/// Unix seconds now, for colouring by age.
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A tile's colour in the active mode. `group` is the folder slot colour (Folder mode).
fn base_color(tile: &Tile, group: Hsla, ctx: &Ctx<'_>) -> Hsla {
    use timberstat_core::config::ColorMode;
    let neutral = ctx.p.muted_foreground;
    if tile.more > 0 {
        return neutral;
    }
    match ctx.mode {
        ColorMode::Folder => {
            if tile.is_dir {
                group
            } else {
                color::file_color(ctx.scheme, &tile.name)
            }
        }
        ColorMode::Kind => match crate::kinds::display_kind(ctx.tree, tile.node) {
            Some(kind) => kind_color(kind),
            None => neutral,
        },
        ColorMode::Age => {
            if tile.is_dir {
                return neutral;
            }
            let modified = ctx
                .tree
                .node(tile.node)
                .and_then(|node| node.metadata().modified_unix_secs);
            match crate::kinds::age_step(modified, ctx.now) {
                Some(step) => age_color(step, ctx.p.focus),
                None => neutral,
            }
        }
    }
}

/// The swatch for a kind.
pub fn kind_color(kind: crate::kinds::Kind) -> Hsla {
    let (hue, saturation) = kind.hue_sat();
    hsla(hue, saturation, 0.55, 1.0)
}

/// Newest files in the accent colour at full strength; colour drains as they age.
pub fn age_color(step: usize, accent: Hsla) -> Hsla {
    let steps = crate::kinds::AGE_STEPS.len().max(2) as f32 - 1.0;
    let fresh = 1.0 - step as f32 / steps;
    hsla(accent.h, 0.08 + 0.72 * fresh, 0.40 + 0.18 * fresh, 1.0)
}

/// Flattens the nested tiles into draw order: each folder before the tiles inside it.
/// Children sit inside the folder below its name strip, so their rectangles never overlap
/// the strip or a sibling, and the last rectangle under a point is the innermost one.
pub fn flatten(tiles: &[Tile], ctx: &Ctx<'_>) -> Vec<Drawn> {
    let mut out = Vec::new();
    place(tiles, [0.0, 0.0, 1.0, 1.0], None, ctx, &mut out);
    out
}

fn place(
    tiles: &[Tile],
    inner: [f32; 4],
    group: Option<Hsla>,
    ctx: &Ctx<'_>,
    out: &mut Vec<Drawn>,
) {
    for (index, tile) in tiles.iter().enumerate() {
        let group_color = group.unwrap_or_else(|| color::folder_color(ctx.scheme, index));
        let r = tile.rect;
        let rect = [
            inner[0] + r.x as f32 * inner[2],
            inner[1] + r.y as f32 * inner[3],
            r.w as f32 * inner[2],
            r.h as f32 * inner[3],
        ];
        let folder = !tile.children.is_empty();
        let base = base_color(tile, group_color, ctx);
        let dim = ctx.query.is_active() && !ctx.query.tile_hits(tile);
        let hovered = ctx.hovered == Some(tile.node);
        let selected = ctx.selected == Some(tile.node);
        let border = if selected {
            ctx.p.foreground
        } else if ctx.query.hits(tile.node) {
            ctx.p.warning
        } else {
            ctx.p.background
        };
        // Folders are a faint wash so their children read; leaves are solid. Hover brightens.
        let strength = match (folder, hovered) {
            (true, false) => 0.3,
            (true, true) => 0.5,
            (false, false) => 0.8,
            (false, true) => 1.0,
        };
        let mut fill = base.opacity(strength);
        let mut ink = ctx.p.background;
        let mut header = None;
        if dim {
            fill = fill.opacity(ctx.dimmed);
            ink = ink.opacity(ctx.dimmed);
        }
        if folder {
            let strip = if dim { base.opacity(ctx.dimmed) } else { base };
            header = Some((ctx.header_u, strip));
        }
        let label_text = (folder || tile.more > 0 || tile.share >= LABEL_SHARE)
            .then(|| format!("{}  {}", tile.name, format_bytes(tile.bytes)));
        let tip = if tile.more > 0 {
            format!(
                "{} smaller items\n{} together  ·  open the folder to see them",
                tile.more,
                format_bytes(tile.bytes)
            )
        } else {
            format!(
                "{}\n{}  ·  {:.1}% of this folder",
                tile.name,
                format_bytes(tile.bytes),
                tile.share * 100.0
            )
        };
        out.push(Drawn {
            node: tile.node,
            rect,
            fill,
            border,
            border_px: if hovered { 2.0 } else { 1.0 },
            header,
            ink,
            label: label_text.map(SharedString::from),
            tip: SharedString::from(tip),
        });
        if folder {
            let inside = [
                rect[0],
                rect[1] + ctx.header_u,
                rect[2],
                (rect[3] - ctx.header_u).max(0.0),
            ];
            place(&tile.children, inside, Some(group_color), ctx, out);
        }
    }
}

/// The innermost drawn tile under a point given in board units.
pub fn hit(drawn: &[Drawn], u: f32, v: f32) -> Option<usize> {
    drawn.iter().rposition(|tile| {
        let [x, y, w, h] = tile.rect;
        u >= x && u < x + w && v >= y && v < y + h
    })
}

/// Paints every drawn tile into `bounds`: a rectangle, a folder's name strip, and its label.
pub fn paint(bounds: Bounds<Pixels>, drawn: &[Drawn], window: &mut Window, cx: &mut App) {
    let font = window.text_style().font();
    // text_xs is 0.75 rem.
    let font_size = window.rem_size() * 0.75;
    let line_height = font_size * 1.3;
    for tile in drawn {
        let rect = to_px(tile.rect, bounds);
        window.paint_quad(quad(
            rect,
            Corners::all(px(0.)),
            tile.fill,
            Edges::all(px(tile.border_px)),
            tile.border,
            BorderStyle::default(),
        ));
        let mut label_origin = rect.origin + point(px(4.), px(1.));
        if let Some((strip, strip_color)) = tile.header {
            let height = bounds.size.height * strip;
            let strip_box = Bounds::new(rect.origin, size(rect.size.width, height));
            window.paint_quad(fill(strip_box, strip_color));
        }
        if tile.header.is_none() {
            label_origin = rect.origin + point(px(4.), px(3.));
        }
        if let Some(text) = &tile.label {
            let avail = rect.size.width - px(8.);
            if let Some(line) = fit(window, text, &font, font_size, tile.ink, avail) {
                let _ = line.paint(label_origin, line_height, TextAlign::Left, None, window, cx);
            }
        }
    }
}

fn to_px(rect: [f32; 4], bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let origin = bounds.origin;
    Bounds::new(
        point(origin.x + px(rect[0] * w), origin.y + px(rect[1] * h)),
        size(px(rect[2] * w), px(rect[3] * h)),
    )
}

/// Shapes `text` so it fits `max_w`, cutting it with an ellipsis when it does not. `None`
/// when not even one character fits.
fn fit(
    window: &mut Window,
    text: &SharedString,
    font: &Font,
    size: Pixels,
    color: Hsla,
    max_w: Pixels,
) -> Option<ShapedLine> {
    if max_w <= px(4.) {
        return None;
    }
    let shape = |window: &mut Window, value: SharedString| {
        let run = TextRun {
            len: value.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window.text_system().shape_line(value, size, &[run], None)
    };
    let whole = shape(window, text.clone());
    if whole.width <= max_w {
        return Some(whole);
    }
    // Binary search for the longest prefix that still fits with the ellipsis.
    let cuts: Vec<usize> = text
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(text.len()))
        .collect();
    let (mut lo, mut hi) = (0usize, cuts.len() - 1);
    let mut best = None;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate = SharedString::from(format!("{}…", &text[..cuts[mid]]));
        let line = shape(window, candidate);
        if line.width <= max_w {
            best = Some(line);
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    best.filter(|_| lo > 0)
}
