//! Treemap painting. One canvas paints every tile, so the board costs one GPUI element rather
//! than one per rectangle. `flatten` turns the cached nested tiles into board-relative
//! rectangles; `paint` and the hit test both read that same list.

use gpui_kit::*;
use timberstat_filesystem::NodeId;

use super::{super::widgets::Palette, color};
use crate::{scan::format_bytes, search::Query, tiles::Tile};

/// One drawn tile, in board units: `rect` is `[x, y, w, h]` with the whole board at 0..1.
pub struct Drawn {
    pub node: NodeId,
    pub rect: [f32; 4],
    pub fill: Hsla,
    /// Cushion shading for a file tile: the top-left and bottom-right colors.
    pub shade: Option<(Hsla, Hsla)>,
    pub border: Hsla,
    pub border_px: f32,
    /// A folder's name strip: its height in board units, its color, and the accent line
    /// drawn along its top edge.
    pub header: Option<(f32, Hsla, Hsla)>,
    pub ink: Hsla,
    /// The name, then the size: on two lines in a tile, left and right in a name strip.
    /// `None` on a tile with no room for text, which is most of them.
    pub label: Option<SharedString>,
    pub size_label: Option<SharedString>,
    /// The hover text, on the hovered tile only.
    pub tip: Option<SharedString>,
}

/// Tiles narrower or shorter than this, in pixels, never show text, so no text is made for them.
const LABEL_MIN_W: f32 = 14.;
const LABEL_MIN_H: f32 = 10.;

/// What `flatten` needs besides the tiles.
pub struct Ctx<'a> {
    pub p: Palette,
    pub query: &'a Query,
    pub selected: Option<NodeId>,
    pub hovered: Option<NodeId>,
    /// The name strip's height as a fraction of the board height.
    pub header_u: f32,
    /// The padding around a folder's contents as fractions of the board width and height.
    pub pad_u: (f32, f32),
    /// The board's size in pixels.
    pub board_px: (f32, f32),
    pub algorithm: crate::partition::Algorithm,
    pub scheme: &'a color::Scheme,
    pub dimmed: f32,
    /// What the colors mean, and the time now for coloring by age.
    pub mode: timberstat_core::config::ColorMode,
    pub now: i64,
}

/// Unix seconds now, for coloring by age.
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A tile's color in the active mode. `group` is the folder slot color (Folder mode).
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
        ColorMode::Kind => match tile.kind {
            Some(kind) => ctx.scheme.kind(kind),
            None => neutral,
        },
        ColorMode::Age => {
            if tile.is_dir {
                return neutral;
            }
            match crate::kinds::age_step(tile.modified, ctx.now) {
                Some(step) => age_color(step, ctx.p.focus),
                None => neutral,
            }
        }
    }
}

/// Newest files in the accent color at full strength; color drains as they age.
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

/// The tones a base color is drawn with on this theme: a folder's body, its name strip, a
/// file tile, and the accent line. Dark themes keep tiles deep so light text reads on them.
struct Tones {
    body: Hsla,
    strip: Hsla,
    tile: Hsla,
    accent: Hsla,
}

fn tones(base: Hsla, dark: bool) -> Tones {
    let sat = base.s;
    if dark {
        Tones {
            body: hsla(base.h, sat * 0.55, 0.17, 1.0),
            strip: hsla(base.h, sat * 0.65, 0.25, 1.0),
            tile: hsla(base.h, sat * 0.70, 0.33, 1.0),
            accent: hsla(base.h, sat.max(0.45), 0.55, 1.0),
        }
    } else {
        Tones {
            body: hsla(base.h, sat * 0.45, 0.93, 1.0),
            strip: hsla(base.h, sat * 0.55, 0.84, 1.0),
            tile: hsla(base.h, sat * 0.60, 0.76, 1.0),
            accent: hsla(base.h, sat.max(0.45), 0.42, 1.0),
        }
    }
}

fn lighten(color: Hsla, by: f32) -> Hsla {
    hsla(color.h, color.s, (color.l + by).clamp(0.0, 1.0), color.a)
}

fn place(
    tiles: &[Tile],
    inner: [f32; 4],
    group: Option<Hsla>,
    ctx: &Ctx<'_>,
    out: &mut Vec<Drawn>,
) {
    let dark = ctx.p.background.l < 0.5;
    let ink_base = if dark {
        hsla(0.0, 0.0, 0.93, 1.0)
    } else {
        hsla(0.0, 0.0, 0.10, 1.0)
    };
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
        let tone = tones(base, dark);
        let dim = ctx.query.is_active() && !ctx.query.tile_hits(tile);
        let hovered = ctx.hovered == Some(tile.node);
        let selected = ctx.selected == Some(tile.node);
        let border = if selected {
            ctx.p.foreground
        } else if ctx.query.hits(tile.node) {
            ctx.p.warning
        } else if folder {
            tone.strip
        } else {
            ctx.p.background
        };
        let lift = if hovered { 0.06 } else { 0.0 };
        let fade = |color: Hsla| {
            if dim {
                color.opacity(ctx.dimmed)
            } else {
                color
            }
        };
        let (fill, shade, header) = if tile.free {
            (fade(ctx.p.background), None, None)
        } else if folder {
            (
                fade(lighten(tone.body, lift)),
                None,
                tile.header.then(|| {
                    (
                        ctx.header_u,
                        fade(lighten(tone.strip, lift)),
                        fade(tone.accent),
                    )
                }),
            )
        } else {
            // Cushion: light from the top left, so each file reads as a raised tile.
            let tile_tone = lighten(tone.tile, lift);
            (
                fade(tile_tone),
                Some((
                    fade(lighten(tile_tone, 0.08)),
                    fade(lighten(tile_tone, -0.07)),
                )),
                None,
            )
        };
        let ink = fade(ink_base);
        let labelled =
            rect[2] * ctx.board_px.0 >= LABEL_MIN_W && rect[3] * ctx.board_px.1 >= LABEL_MIN_H;
        out.push(Drawn {
            node: tile.node,
            rect,
            fill,
            shade,
            border,
            border_px: if hovered || selected {
                2.0
            } else {
                match ctx.algorithm {
                    crate::partition::Algorithm::SliceDice => 0.0,
                    crate::partition::Algorithm::Binary => 2.0,
                    crate::partition::Algorithm::Squarify => 1.0,
                }
            },
            header,
            ink,
            label: labelled.then(|| SharedString::from(tile.name.clone())),
            size_label: labelled.then(|| SharedString::from(format_bytes(tile.bytes))),
            tip: hovered.then(|| tip(tile)),
        });
        if folder {
            let (pad_x, pad_y) = ctx.pad_u;
            // Mirrors the layout: inside the strip and padding, or the whole box without one.
            let inside = if tile.header {
                [
                    rect[0] + pad_x,
                    rect[1] + ctx.header_u,
                    (rect[2] - 2.0 * pad_x).max(0.0),
                    (rect[3] - ctx.header_u - pad_y).max(0.0),
                ]
            } else {
                rect
            };
            place(&tile.children, inside, Some(group_color), ctx, out);
        }
    }
}

/// The hover text of a tile.
fn tip(tile: &Tile) -> SharedString {
    let text = if tile.free {
        format!(
            "Free space\n{} not used on this drive",
            format_bytes(tile.bytes)
        )
    } else if tile.more > 0 {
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
    SharedString::from(text)
}

/// The innermost drawn tile under a point given in board units.
pub fn hit(drawn: &[Drawn], u: f32, v: f32) -> Option<usize> {
    drawn.iter().rposition(|tile| {
        let [x, y, w, h] = tile.rect;
        u >= x && u < x + w && v >= y && v < y + h
    })
}

/// The corners of `rect` that sit in a rounded corner of the map take the map's radius.
fn corner_radii(
    rect: Bounds<Pixels>,
    bounds: Bounds<Pixels>,
    board: Corners<Pixels>,
) -> Corners<Pixels> {
    let close = |a: Pixels, b: Pixels| (a - b).abs() < px(1.);
    let left = close(rect.left(), bounds.left());
    let right = close(rect.right(), bounds.right());
    let top = close(rect.top(), bounds.top());
    let bottom = close(rect.bottom(), bounds.bottom());
    let pick = |touches: bool, radius: Pixels| if touches { radius } else { px(0.) };
    Corners {
        top_left: pick(top && left, board.top_left),
        top_right: pick(top && right, board.top_right),
        bottom_right: pick(bottom && right, board.bottom_right),
        bottom_left: pick(bottom && left, board.bottom_left),
    }
}

/// Paints every drawn tile into `bounds`: a rectangle, a folder's name strip, and its label.
/// `board` holds the radius of each of the map's corners; a tile in one of them is cut to it.
pub fn paint(
    bounds: Bounds<Pixels>,
    board: Corners<Pixels>,
    drawn: &[Drawn],
    window: &mut Window,
    cx: &mut App,
) {
    let font = window.text_style().font();
    // text_xs is 0.75 rem.
    let font_size = window.rem_size() * 0.75;
    let line_height = font_size * 1.3;
    for tile in drawn {
        let rect = to_px(tile.rect, bounds);
        let background: Background = match tile.shade {
            Some((light, deep)) => linear_gradient(
                135.,
                linear_color_stop(light, 0.),
                linear_color_stop(deep, 1.),
            ),
            None => tile.fill.into(),
        };
        let corners = corner_radii(rect, bounds, board);
        window.paint_quad(quad(
            rect,
            corners,
            background,
            Edges::all(px(tile.border_px)),
            tile.border,
            BorderStyle::default(),
        ));
        let muted = tile.ink.opacity(tile.ink.a * 0.62);
        if let Some((strip, strip_color, accent)) = tile.header {
            let height = bounds.size.height * strip;
            let strip_box = Bounds::new(rect.origin, size(rect.size.width, height));
            window.paint_quad(fill(strip_box, strip_color).corner_radii(Corners {
                bottom_left: px(0.),
                bottom_right: px(0.),
                ..corners
            }));
            // The accent line stops short of a rounded corner instead of crossing it.
            window.paint_quad(fill(
                Bounds::new(
                    rect.origin + point(corners.top_left, px(0.)),
                    size(
                        rect.size.width - corners.top_left - corners.top_right,
                        px(2.),
                    ),
                ),
                accent,
            ));
            // Name on the left, size on the right, the name giving way first.
            let text_y = rect.origin.y + (height - line_height) / 2. + px(1.);
            let mut name_room = rect.size.width - px(10.);
            if let Some(size_text) = &tile.size_label
                && let Some(line) = fit(window, size_text, &font, font_size, muted, name_room / 2.)
            {
                let x = rect.origin.x + rect.size.width - px(5.) - line.width;
                name_room = x - rect.origin.x - px(10.);
                let _ = line.paint(
                    point(x, text_y),
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            if let Some(text) = &tile.label
                && let Some(line) = fit(window, text, &font, font_size, tile.ink, name_room)
            {
                let origin = point(rect.origin.x + px(5.), text_y);
                let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
            }
            continue;
        }
        // A file tile: name, then the size under it when there is room for both lines. Most
        // tiles are too small for any text; skip shaping for those.
        if rect.size.width < px(28.) || rect.size.height < line_height + px(4.) {
            continue;
        }
        let avail = rect.size.width - px(8.);
        let origin = rect.origin + point(px(4.), px(3.));
        if let Some(text) = &tile.label
            && rect.size.height >= line_height + px(4.)
            && let Some(line) = fit(window, text, &font, font_size, tile.ink, avail)
        {
            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
            if let Some(size_text) = &tile.size_label
                && rect.size.height >= line_height * 2. + px(6.)
                && let Some(line) = fit(window, size_text, &font, font_size, muted, avail)
            {
                let below = origin + point(px(0.), line_height);
                let _ = line.paint(below, line_height, TextAlign::Left, None, window, cx);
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

#[cfg(test)]
mod corner_tests {
    use gpui_kit::{Bounds, Corners, point, px, size};

    use super::corner_radii;

    #[test]
    fn only_the_corners_touching_the_maps_corners_are_rounded() {
        let map = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(80.)));
        let board = Corners::all(px(8.));
        let tile = |x: f32, y: f32, w: f32, h: f32| {
            corner_radii(
                Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                map,
                board,
            )
        };
        let top_left = tile(0., 0., 40., 30.);
        assert_eq!(top_left.top_left, px(8.));
        assert_eq!(top_left.top_right, px(0.));
        assert_eq!(top_left.bottom_left, px(0.));
        assert_eq!(tile(40., 30., 60., 50.).bottom_right, px(8.));
        assert_eq!(tile(10., 10., 20., 20.), Corners::all(px(0.)));
        assert_eq!(tile(0., 0., 100., 80.), board);
    }
}
