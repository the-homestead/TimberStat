//! The Scan comparison widget body: the snapshots of the scanned folder, the change summary
//! between two of them, the changed entries, the folders that grew or shrank, and the growth
//! trend across all of them. Every number comes from `compare_model`, which wraps the same
//! `compare` and `growth_trend` the CLI calls.

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{button::Button, empty::EmptyContent, tag::Tag, *};
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;
use timberstat_scan_comparison::{ChangeCategory, EntryChange, GrowthTrend, ScanComparison};

use super::{
    Shell, empty_state,
    widgets::{Palette, Stat, section_heading, stat_grid},
};
use crate::{
    compare_model::{self, CHANGES_SHOWN, FOLDERS_SHOWN, SnapshotRow, TrendRow},
    scan::{format_bytes, format_count},
};

/// The note above the growth trend rows.
const TREND_ROWS_NOTE: &str =
    "Oldest first. Each row shows the folder's total and its change since the row above.";

/// The widget body for the current comparison state.
pub(super) fn body(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    if shell.tree.is_none() {
        return empty_state::no_tree(WidgetKind::Compare, shell.is_scanning());
    }
    let ui = &shell.compare;
    let mut sheet = div()
        .v_flex()
        .gap_3()
        .child(header(ui.busy, p, handle.clone()));
    if let Some(message) = &ui.error {
        sheet = sheet.child(div().text_sm().text_color(p.danger).child(message.clone()));
    }
    if ui.snapshots.is_empty() && ui.busy.is_none() {
        return sheet.child(no_snapshots(handle));
    }
    sheet = sheet.child(snapshot_list(
        &ui.snapshots,
        ui.before.as_deref(),
        ui.after.as_deref(),
        ui.busy.is_some(),
        p,
        handle,
    ));
    if let Some(outcome) = &ui.outcome {
        sheet = sheet
            .child(summary(&outcome.comparison, ui.unreadable, p))
            .child(changes(&outcome.comparison, p))
            .child(folders(&outcome.comparison, p))
            .child(trend(&outcome.trend, p));
    }
    sheet
}

/// The heading, the status line while a job runs, and the Save snapshot action.
fn header(busy: Option<&'static str>, p: Palette, handle: Entity<Shell>) -> Div {
    let mut row = div()
        .h_flex()
        .gap_3()
        .items_center()
        .child(section_heading("Scan comparison", p).flex_1());
    if let Some(label) = busy {
        row = row.child(Tag::secondary().child(label));
    }
    row.child(
        Button::new("compare-save")
            .outline()
            .label("Save snapshot")
            .disabled(busy.is_some())
            .on_click(move |_, _, cx| {
                handle.update(cx, |shell, cx| shell.save_snapshot(cx));
            }),
    )
}

/// Before any snapshot: what the widget does, and the button that takes the first one.
fn no_snapshots(handle: Entity<Shell>) -> Div {
    let save = Button::new("compare-save-empty")
        .outline()
        .label("Save snapshot")
        .on_click(move |_, _, cx| {
            handle.update(cx, |shell, cx| shell.save_snapshot(cx));
        });
    empty_state::centred(
        empty_state::empty(
            Glyph::Layers,
            "No snapshots of this folder",
            "Save the scan to keep a snapshot. A comparison needs two; the growth trend needs three.",
        )
        .content(EmptyContent::new().child(save)),
    )
}

/// The saved snapshots, newest first, with Before and After picks and the role of each.
fn snapshot_list(
    rows: &[SnapshotRow],
    before: Option<&str>,
    after: Option<&str>,
    busy: bool,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let mut list = div()
        .v_flex()
        .gap_1()
        .child(section_heading("Snapshots", p));
    for (index, row) in rows.iter().enumerate() {
        let id = row.id.clone();
        let (pick_before, pick_after) = (id.clone(), id.clone());
        let (handle_before, handle_after) = (handle.clone(), handle.clone());
        let mut line = div()
            .h_flex()
            .gap_2()
            .items_center()
            .py_1()
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .truncate()
                    .child(row.label.clone()),
            );
        if before == Some(row.id.as_str()) {
            line = line.child(Tag::secondary().child("Before"));
        }
        if after == Some(row.id.as_str()) {
            line = line.child(Tag::secondary().child("After"));
        }
        line = line
            .child(
                Button::new(format!("cmp-before-{index}"))
                    .outline()
                    .label("Before")
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        handle_before
                            .update(cx, |shell, cx| shell.pick_before(pick_before.clone(), cx));
                    }),
            )
            .child(
                Button::new(format!("cmp-after-{index}"))
                    .outline()
                    .label("After")
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        handle_after
                            .update(cx, |shell, cx| shell.pick_after(pick_after.clone(), cx));
                    }),
            );
        list = list.child(line);
    }
    list
}

/// Counts and totals between the two picked snapshots.
fn summary(comparison: &ScanComparison, unreadable: usize, p: Palette) -> Div {
    let counts = compare_model::change_counts(comparison);
    let total = &comparison.total;
    let stats = [
        Stat {
            label: "New",
            value: format_count(counts.new as u64),
        },
        Stat {
            label: "Deleted",
            value: format_count(counts.deleted as u64),
        },
        Stat {
            label: "Modified",
            value: format_count(counts.modified as u64),
        },
        Stat {
            label: "Net change",
            value: compare_model::signed_bytes(total.logical),
        },
        Stat {
            label: "Total before",
            value: format_bytes(compare_model::bytes_u64(total.before.logical)),
        },
        Stat {
            label: "Total after",
            value: format_bytes(compare_model::bytes_u64(total.after.logical)),
        },
    ];
    let mut section = div()
        .v_flex()
        .gap_2()
        .child(section_heading("Change summary", p))
        .child(stat_grid(&stats, p))
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!(
                    "{} vs {} · sizes are logical bytes",
                    compare_model::timestamp_label(comparison.before_timestamp_unix_secs),
                    compare_model::timestamp_label(comparison.after_timestamp_unix_secs)
                )),
        );
    if unreadable > 0 {
        section = section.child(div().text_xs().text_color(p.warning).child(format!(
            "{unreadable} saved snapshot file(s) could not be read and are left out."
        )));
    }
    section
}

/// Changed entries, largest change first, each with its category colour and a bar.
fn changes(comparison: &ScanComparison, p: Palette) -> Div {
    let ranked = compare_model::ranked_changes(comparison);
    let mut section = div().v_flex().gap_1().child(section_heading("Changes", p));
    let Some(largest) = ranked.first().map(|change| change.logical_delta().abs()) else {
        return section.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("No entries changed between these snapshots."),
        );
    };
    for change in ranked.iter().take(CHANGES_SHOWN) {
        section = section.child(change_row(change, largest, p));
    }
    if ranked.len() > CHANGES_SHOWN {
        section = section.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!(
                    "{} more not shown",
                    format_count((ranked.len() - CHANGES_SHOWN) as u64)
                )),
        );
    }
    section
}

fn change_row(change: &EntryChange, largest: i128, p: Palette) -> Div {
    let color = category_color(change.category, p);
    let delta = change.logical_delta();
    div()
        .v_flex()
        .gap_1()
        .py_1()
        .border_b_1()
        .border_color(p.border)
        .child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .child(div().size(px(8.)).rounded(p.radius_sm).bg(color))
                .child(
                    div()
                        .w(px(64.))
                        .text_xs()
                        .text_color(color)
                        .child(compare_model::category_label(change.category)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .truncate()
                        .child(change.path.display().to_string()),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(delta_color(delta, p))
                        .child(compare_model::signed_bytes(delta)),
                ),
        )
        .child(bar(compare_model::bar_fraction(delta, largest), color, p))
}

/// Folders whose subtree size changed, largest change first.
fn folders(comparison: &ScanComparison, p: Palette) -> Div {
    let ranked = compare_model::ranked_folders(comparison);
    let mut section = div()
        .v_flex()
        .gap_1()
        .child(section_heading("Growth by folder", p));
    let Some(largest) = ranked.first().map(|folder| folder.delta.logical.abs()) else {
        return section.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("No folder changed size."),
        );
    };
    for (index, folder) in ranked.iter().take(FOLDERS_SHOWN).enumerate() {
        let delta = folder.delta.logical;
        section = section.child(
            div()
                .id(("cmp-folder", index))
                .v_flex()
                .gap_1()
                .py_1()
                .child(
                    div()
                        .h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .truncate()
                                .child(folder.path.display().to_string()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(delta_color(delta, p))
                                .child(compare_model::signed_bytes(delta)),
                        ),
                )
                .child(bar(
                    compare_model::bar_fraction(delta, largest),
                    p.chart[0],
                    p,
                )),
        );
    }
    section
}

/// The growth trend across every snapshot of the folder, or the reason there is none.
fn trend(trend: &Result<GrowthTrend, String>, p: Palette) -> Div {
    let section = div()
        .v_flex()
        .gap_1()
        .child(section_heading("Growth trend", p));
    match trend {
        Err(reason) => section.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child(reason.clone()),
        ),
        Ok(growth) => {
            let rows = compare_model::trend_rows(growth);
            let mut list = section.child(
                div()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(TREND_ROWS_NOTE),
            );
            for row in &rows {
                list = list.child(trend_row(row, p));
            }
            list
        }
    }
}

fn trend_row(row: &TrendRow, p: Palette) -> Div {
    div()
        .h_flex()
        .gap_3()
        .items_center()
        .py_1()
        .child(
            div()
                .w(px(150.))
                .flex_shrink_0()
                .text_xs()
                .truncate()
                .child(row.label.clone()),
        )
        .child(
            div()
                .w(px(72.))
                .flex_shrink_0()
                .text_right()
                .text_sm()
                .child(row.total.clone()),
        )
        .child(
            div()
                .w(px(72.))
                .flex_shrink_0()
                .text_right()
                .text_sm()
                .text_color(p.muted_foreground)
                .child(row.since_previous.clone().unwrap_or_else(|| "—".into())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(bar(row.fraction, p.chart[0], p)),
        )
}

/// A thin track with a filled part of `fraction` of its width.
fn bar(fraction: f32, color: Hsla, p: Palette) -> Div {
    div()
        .h(px(6.))
        .w_full()
        .rounded(p.radius_sm)
        .overflow_hidden()
        .bg(p.border)
        .child(
            div()
                .h_full()
                .rounded(p.radius_sm)
                .w(relative(fraction))
                .bg(color),
        )
}

/// Colour for a change kind: new in the first chart colour, deleted in the danger colour,
/// modified in the warning colour.
fn category_color(category: ChangeCategory, p: Palette) -> Hsla {
    match category {
        ChangeCategory::New => p.chart[0],
        ChangeCategory::Deleted => p.danger,
        ChangeCategory::Modified => p.warning,
    }
}

/// Growth reads in the warning colour, shrinkage in the muted one.
fn delta_color(delta: i128, p: Palette) -> Hsla {
    if delta > 0 {
        p.warning
    } else {
        p.muted_foreground
    }
}
