//! Shared visual pieces: the color palette, stat cards, section headings, and the
//! text shown for each phase.

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_filesystem::NodeId;

use super::Shell;
use crate::{
    explore::{self, Basis},
    scan::{format_bytes, format_count},
};

impl Shell {
    pub fn hover_node(&mut self, node: NodeId, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.node_hover == Some((node, at)) {
            return;
        }
        self.node_hover = Some((node, at));
        cx.notify();
    }

    pub fn leave_node(&mut self, cx: &mut Context<Self>) {
        if self.node_hover.take().is_some() {
            cx.notify();
        }
    }
}

/// Colors copied out of the theme once per frame, so no borrow of `cx` is held.
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Hsla,
    pub foreground: Hsla,
    pub surface: Hsla,
    pub muted_foreground: Hsla,
    pub border: Hsla,
    pub warning: Hsla,
    /// Error text, such as a search that does not parse.
    pub danger: Hsla,
    /// Theme chart colors, in order, for pie slices, treemap tiles and sunburst rings.
    pub chart: [Hsla; 5],
    /// The color of the keyboard focus ring: the theme's ring color.
    pub focus: Hsla,
    /// The theme's corner radius, for cards and panels.
    ///
    /// GPUI's own `rounded_sm/md/lg` are hardcoded Tailwind rems (4/6/8 px) baked in by a proc
    /// macro, so they ignore the radius the user picked. The app's surfaces read these instead.
    pub radius: Pixels,
    /// Half the radius, for chips, rows and small controls.
    pub radius_sm: Pixels,
    /// The large radius, for boards and panels.
    pub radius_lg: Pixels,
}

impl Palette {
    pub fn from_app(cx: &App) -> Self {
        let colors = &cx.theme().colors;
        let radius = cx.theme().radius;
        Self {
            background: colors.background,
            foreground: colors.foreground,
            surface: colors.list,
            muted_foreground: colors.muted_foreground,
            border: colors.border,
            warning: colors.warning,
            danger: colors.danger,
            focus: colors.ring,
            chart: [
                colors.chart_1,
                colors.chart_2,
                colors.chart_3,
                colors.chart_4,
                colors.chart_5,
            ],
            radius,
            radius_sm: radius / 2.,
            radius_lg: cx.theme().radius_lg,
        }
    }
}

/// One labelled value in a result card.
pub struct Stat {
    pub label: &'static str,
    pub value: String,
}

/// Formats a byte count for display, or "n/a" when it is unknown.
pub fn bytes_or_na(value: Option<u64>) -> String {
    value.map_or_else(|| "n/a".to_string(), crate::scan::format_bytes)
}

/// Stats as a dense sheet: label on the left, value on the right, one thin rule per row.
/// Rows flow into as many columns as the width allows (each column at least 160 px).
pub fn stat_grid(stats: &[Stat], p: Palette) -> Div {
    let mut grid = div().h_flex().flex_wrap().gap_x_4();
    for stat in stats {
        grid = grid.child(
            div()
                .h_flex()
                .flex_1()
                .min_w(px(160.))
                .justify_between()
                .items_center()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(p.border)
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child(stat.label),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(stat.value.clone()),
                ),
        );
    }
    grid
}

/// Small uppercase heading above a group of controls or results.
pub fn section_heading(title: &str, p: Palette) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.muted_foreground)
        .child(title.to_uppercase())
}

/// Centerd message for empty and busy states.
pub fn message_block(title: &str, detail: &str, p: Palette) -> Div {
    div()
        .v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child(detail.to_string()),
        )
}

/// Human-readable entries count, e.g. `12,345 entries so far`.
pub fn entries_text(count: u64) -> String {
    format!("{} entries so far", format_count(count))
}

/// A hover card that follows the pointer and always stays inside the window: drawn after
/// everything else, so a widget's clipping cannot cut it, and flipped to the other side of
/// the pointer when it would cross the window's right or bottom edge. `at` is in window
/// coordinates.
pub fn floating_card(at: Point<Pixels>, card: Div) -> Deferred {
    deferred(
        anchored()
            .position(at)
            .offset(point(px(14.), px(14.)))
            .child(card),
    )
    .with_priority(3)
}

/// The body of a hover card: a bold first line, then muted detail lines.
pub fn hover_card_body(title: String, lines: Vec<String>, p: Palette) -> Div {
    let mut card = div()
        .v_flex()
        .gap_1()
        .p_2()
        .min_w(px(180.))
        .max_w(px(320.))
        .rounded(p.radius)
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .shadow_md()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        );
    for line in lines {
        card = card.child(div().text_xs().text_color(p.muted_foreground).child(line));
    }
    card
}

/// A clean hover card for any tree node: path, kind, sizes, modified time and share.
pub fn node_hover_card(
    files: &timberstat_filesystem::FileTree,
    node: NodeId,
    basis: Basis,
    p: Palette,
) -> Div {
    let Some(entry) = files.node(node) else {
        return hover_card_body("Unknown item".into(), Vec::new(), p);
    };
    let path = files
        .path_of(node)
        .map_or_else(String::new, |path| path.display().to_string());
    let kind = if entry.kind() == timberstat_filesystem::EntryKind::Directory {
        "Folder"
    } else {
        "File"
    };
    let bytes = explore::bytes_of(files, node, basis);
    let mut lines = vec![kind.to_string(), format!("Size: {}", format_bytes(bytes))];
    if basis == Basis::Allocated {
        lines.push(format!(
            "Logical: {}",
            format_bytes(explore::bytes_of(files, node, Basis::Logical))
        ));
    } else if let Some(allocated) = explore::allocated_of(files, node) {
        lines.push(format!("On disk: {}", format_bytes(allocated)));
    }
    if let Some(modified) = entry.metadata().modified_unix_secs {
        lines.push(format!(
            "Modified: {} UTC",
            crate::tree_model::format_modified(modified)
        ));
    }
    if let Some(parent) = entry.parent() {
        let whole = explore::bytes_of(files, parent, basis);
        if whole > 0 {
            lines.push(format!(
                "Share: {:.1}% of parent",
                bytes as f64 * 100.0 / whole as f64
            ));
        }
    }
    hover_card_body(path, lines, p)
}
