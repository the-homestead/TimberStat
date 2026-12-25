//! The Heatmap, Timeline and Composition widgets. The figures come from `crate::insights`,
//! computed on a worker when the focus, the size basis or the tree changes; nothing here walks
//! the tree.

use gpui_kit::component::*;
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;

use super::{Shell, empty_state, views, widgets::*};
use crate::{
    insights::{AGE_BUCKETS, Insights, SIZE_CLASSES, month_label},
    scan::{format_bytes, format_count},
};

/// Largest files that Composition names. The Largest files widget lists the rest.
const COMPOSITION_FILES: usize = 15;

/// The figures, or the widget's empty or waiting state.
pub(super) fn ready(shell: &Shell, kind: WidgetKind, p: Palette) -> Result<&Insights, Div> {
    if shell.tree.is_none() {
        return Err(empty_state::no_tree(kind, shell.is_scanning()));
    }
    match shell.insights.as_deref() {
        Some(insights) if insights.files > 0 => Ok(insights),
        Some(_) => Err(centerd_note(
            "No files here",
            "The focused folder holds no files.",
            p,
        )),
        None => Err(centerd_note("Working", "Adding up the focused folder…", p)),
    }
}

fn centerd_note(title: &str, detail: &str, p: Palette) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(message_block(title, detail, p))
}

fn caption(text: String, p: Palette) -> Div {
    div().text_xs().text_color(p.muted_foreground).child(text)
}

/// A horizontal bar as wide as `share` of the track.
fn bar(share: f32, color: Hsla, p: Palette) -> Div {
    div()
        .flex_1()
        .h(px(10.))
        .rounded(p.radius_sm)
        .bg(p.border.opacity(0.35))
        .child(
            div()
                .h_full()
                .rounded(p.radius_sm)
                .w(relative(share.clamp(0.0, 1.0)))
                .bg(color),
        )
}

/// Heatmap: the largest children of the focus by file age. Brighter cells hold more bytes.
pub(super) fn heatmap(shell: &Shell, p: Palette) -> Div {
    let insights = match ready(shell, WidgetKind::Heatmap, p) {
        Ok(insights) => insights,
        Err(empty) => return empty,
    };
    if !insights.dated {
        return centerd_note(
            "No dates in this scan",
            "This scan recorded no modification times, so file age cannot be shown.",
            p,
        );
    }
    let peak = insights
        .heat
        .iter()
        .flat_map(|row| row.cells.iter().copied())
        .max()
        .unwrap_or(0)
        .max(1);
    let label_w = px(150.);
    let mut header = div()
        .h_flex()
        .gap_1()
        .child(div().w(label_w).flex_shrink_0());
    for (label, _) in AGE_BUCKETS {
        header = header.child(
            div()
                .flex_1()
                .min_w(px(36.))
                .text_xs()
                .text_center()
                .text_color(p.muted_foreground)
                .child(label),
        );
    }
    let mut grid = div().v_flex().gap_1().w_full().child(caption(
        "Bytes by how long ago files were last changed. Brighter: more bytes.".into(),
        p,
    ));
    grid = grid.child(header);
    for (index, row) in insights.heat.iter().enumerate() {
        let mut line = div().h_flex().gap_1().items_center().child(
            div()
                .w(label_w)
                .flex_shrink_0()
                .text_xs()
                .truncate()
                .child(row.name.clone()),
        );
        for (column, bytes) in row.cells.iter().enumerate() {
            // Square-root scale, so a few huge files do not wash out everything else.
            let heat = (*bytes as f64 / peak as f64).sqrt() as f32;
            let cell = div()
                .id(("heat", index * AGE_BUCKETS.len() + column))
                .flex_1()
                .min_w(px(36.))
                .h(px(20.))
                .rounded(p.radius_sm)
                .bg(if *bytes == 0 {
                    p.border.opacity(0.2)
                } else {
                    p.focus.opacity(0.15 + 0.85 * heat)
                });
            let tip = format!(
                "{}: {} changed within {}",
                row.name,
                format_bytes(*bytes),
                AGE_BUCKETS[column].0
            );
            line = line.child(cell.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            }));
        }
        grid = grid.child(line);
    }
    if insights.undated_bytes > 0 {
        grid = grid.child(caption(
            format!(
                "{} in files with no recorded date are not shown.",
                format_bytes(insights.undated_bytes)
            ),
            p,
        ));
    }
    grid
}

/// Timeline: bytes last changed in each of the last 24 months.
pub(super) fn timeline(shell: &Shell, p: Palette) -> Div {
    let insights = match ready(shell, WidgetKind::Timeline, p) {
        Ok(insights) => insights,
        Err(empty) => return empty,
    };
    if !insights.dated {
        return centerd_note(
            "No dates in this scan",
            "This scan recorded no modification times, so there is no timeline.",
            p,
        );
    }
    let peak = insights
        .months
        .iter()
        .map(|m| m.bytes)
        .max()
        .unwrap_or(0)
        .max(1);
    let mut list = div().v_flex().gap_1().w_full().child(caption(
        "Bytes by the month files were last modified (UTC).".into(),
        p,
    ));
    for month in insights.months.iter().rev() {
        list = list.child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .text_xs()
                .child(div().w(px(56.)).flex_shrink_0().child(month_label(month)))
                .child(bar(month.bytes as f32 / peak as f32, p.focus, p))
                .child(
                    div()
                        .w(px(150.))
                        .flex_shrink_0()
                        .text_right()
                        .text_color(p.muted_foreground)
                        .child(format!(
                            "{} · {} files",
                            format_bytes(month.bytes),
                            format_count(month.files)
                        )),
                ),
        );
    }
    list = list.child(caption(
        format!(
            "Older than 24 months: {}. No date recorded: {}.",
            format_bytes(insights.older_bytes),
            format_bytes(insights.undated_bytes)
        ),
        p,
    ));
    list
}

/// Composition: categories, sizes and the largest files under the focus.
pub(super) fn composition(shell: &Shell, p: Palette) -> Div {
    let insights = match ready(shell, WidgetKind::Composition, p) {
        Ok(insights) => insights,
        Err(empty) => return empty,
    };
    let total = insights.bytes.max(1);
    let mut page = div().v_flex().gap_3().w_full().child(caption(
        format!(
            "{} files · {}",
            format_count(insights.files),
            format_bytes(insights.bytes)
        ),
        p,
    ));

    // One stacked strip, then a row per category.
    let mut strip = div()
        .h_flex()
        .w_full()
        .h(px(14.))
        .rounded(p.radius_sm)
        .overflow_hidden();
    for (index, (_, bytes, _)) in insights.categories.iter().enumerate() {
        strip = strip.child(
            div()
                .h_full()
                .w(relative(*bytes as f32 / total as f32))
                .bg(views::slot_color(index, false, p)),
        );
    }
    let mut kinds = div()
        .v_flex()
        .gap_1()
        .child(section("By type", p))
        .child(strip);
    for (index, (category, bytes, files)) in insights.categories.iter().enumerate() {
        kinds = kinds.child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .text_xs()
                .child(
                    div()
                        .size(px(10.))
                        .rounded(p.radius_sm)
                        .bg(views::slot_color(index, false, p)),
                )
                .child(div().w(px(150.)).flex_shrink_0().child(category.label()))
                .child(bar(
                    *bytes as f32 / total as f32,
                    views::slot_color(index, false, p),
                    p,
                ))
                .child(
                    div()
                        .w(px(160.))
                        .flex_shrink_0()
                        .text_right()
                        .text_color(p.muted_foreground)
                        .child(format!(
                            "{} · {:.1}% · {} files",
                            format_bytes(*bytes),
                            *bytes as f64 * 100.0 / total as f64,
                            format_count(*files)
                        )),
                ),
        );
    }
    page = page.child(kinds);

    let most_files = insights
        .sizes
        .iter()
        .map(|(files, _)| *files)
        .max()
        .unwrap_or(0)
        .max(1);
    let mut sizes = div()
        .v_flex()
        .gap_1()
        .child(section("By file size (count)", p));
    for ((label, _), (files, bytes)) in SIZE_CLASSES.iter().zip(insights.sizes.iter()) {
        sizes = sizes.child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .text_xs()
                .child(div().w(px(80.)).flex_shrink_0().child(*label))
                .child(bar(*files as f32 / most_files as f32, p.focus, p))
                .child(
                    div()
                        .w(px(160.))
                        .flex_shrink_0()
                        .text_right()
                        .text_color(p.muted_foreground)
                        .child(format!(
                            "{} files · {}",
                            format_count(*files),
                            format_bytes(*bytes)
                        )),
                ),
        );
    }
    page = page.child(sizes);

    let mut largest = div().v_flex().gap_1().child(section("Largest files", p));
    for file in insights.largest.iter().take(COMPOSITION_FILES) {
        largest = largest.child(
            div()
                .h_flex()
                .gap_2()
                .text_xs()
                .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
                .child(
                    div()
                        .text_color(p.muted_foreground)
                        .child(format_bytes(file.bytes)),
                ),
        );
    }
    page.child(largest)
}

fn section(title: &str, p: Palette) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.foreground)
        .child(title.to_string())
}
