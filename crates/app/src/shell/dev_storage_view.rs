//! The Developer storage widget: what the scanned tree holds for developer tooling. It lists
//! totals by category, the largest repositories and build artifacts, the cleanup review queue,
//! and the folders that hold the most developer data. It is read only. Nothing here deletes,
//! moves or marks a file, and the review queue is a list to check, not a list to remove. A click
//! or Enter on an item opens it in the charts.

use gpui_kit::component::{tooltip::Tooltip, *};
use gpui_kit::*;
use timberstat_core::workspace::WidgetKind;
use timberstat_dev_storage::{
    Category, DevStorageReport, DirectoryDistribution, InsightItem, IssueKind,
};

use super::{Shell, empty_state, widgets::*};
use crate::scan::{format_bytes, format_count};

/// Rows drawn in each list before it stops. Each list says how many it left out.
const MAX_ROWS: usize = 6;

/// The widget body for the scanned tree, from the report cached when the tree was installed.
pub(super) fn body(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let Some(report) = shell.dev_storage.as_deref() else {
        if shell.dev_storage_task.is_some() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(message_block(
                    "Analysing developer storage",
                    "Reading the scanned tree for repositories, build output and caches. Nothing on disk is opened.",
                    p,
                ));
        }
        return empty_state::no_tree(WidgetKind::DevStorage, shell.is_scanning());
    };
    if report.items.is_empty() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(message_block(
                "No developer storage found",
                "The scanned tree holds no repositories, build output, caches or virtual environments that the rules recognize.",
                p,
            ));
    }
    let mut column = div()
        .v_flex()
        .gap_4()
        .w_full()
        .child(summary_line(report, p))
        .child(categories(report, p))
        .child(item_list(
            "Largest repositories",
            "dev-repo",
            &report.largest_repositories(MAX_ROWS),
            p,
            &handle,
        ))
        .child(item_list(
            "Largest build artifacts",
            "dev-build",
            &report.largest_build_artifacts(MAX_ROWS),
            p,
            &handle,
        ))
        .child(candidates(report, p, &handle))
        .child(directories(report, p));
    let unreadable = report
        .issues
        .iter()
        .filter(|issue| issue.kind == IssueKind::Unreadable)
        .count();
    if unreadable > 0 {
        column = column.child(caption(
            format!(
                "{} locations could not be fully read, so their sizes may be low.",
                format_count(unreadable as u64)
            ),
            p,
        ));
    }
    column
}

/// One line above the lists: how many items were found, and the history status.
fn summary_line(report: &DevStorageReport, p: Palette) -> Div {
    let count = report.items.len() as u64;
    let noun = if count == 1 { "item" } else { "items" };
    caption(
        format!(
            "{} developer {noun} found · {}",
            format_count(count),
            report.history_status()
        ),
        p,
    )
}

/// Totals per category, largest first. Categories can nest, so the totals are never summed.
fn categories(report: &DevStorageReport, p: Palette) -> Div {
    let mut rows: Vec<(&Category, u64, u64)> = report
        .category_totals
        .iter()
        .filter(|(_, total)| total.item_count > 0)
        .map(|(category, total)| (category, total.logical_size, total.item_count))
        .collect();
    rows.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| left.0.label().cmp(right.0.label()))
    });
    let mut section = div()
        .v_flex()
        .gap_1()
        .w_full()
        .child(section_heading("By category", p))
        .child(caption(
            "Categories can nest, so their sizes are not added together.".to_string(),
            p,
        ));
    for (category, bytes, count) in rows {
        let files = if count == 1 {
            "1 item".to_string()
        } else {
            format!("{} items", format_count(count))
        };
        section = section.child(row(
            category.label().to_string(),
            format_bytes(bytes),
            Some(files),
            p,
        ));
    }
    section
}

/// A titled list of inventory items, each with its name, size and path. Empty lists say so.
fn item_list(
    title: &str,
    key: &'static str,
    items: &[&InsightItem],
    p: Palette,
    handle: &Entity<Shell>,
) -> Div {
    let mut section = div()
        .v_flex()
        .gap_1()
        .w_full()
        .child(section_heading(title, p));
    if items.is_empty() {
        return section.child(caption("None found.".to_string(), p));
    }
    for item in items {
        section = section.child(item_row(key, item, item.logical_size, p, handle));
    }
    section
}

/// The review queue: estimated reclaimable bytes, largest first. Read only, so no action here.
fn candidates(report: &DevStorageReport, p: Palette, handle: &Entity<Shell>) -> Div {
    let queue = report.cleanup_candidates();
    let mut section = div()
        .v_flex()
        .gap_1()
        .w_full()
        .child(section_heading("Cleanup candidates · review only", p))
        .child(caption(
            "Nothing is removed from here. Size or age alone does not make a path safe to delete."
                .to_string(),
            p,
        ));
    if queue.is_empty() {
        return section.child(caption("No candidates found.".to_string(), p));
    }
    for item in queue.iter().take(MAX_ROWS) {
        section = section.child(
            item_row("dev-candidate", item, item.reclaimable_size, p, handle).child(caption(
                format!(
                    "{} · risk: {} · {}",
                    item.category.label(),
                    item.risk.text,
                    item.action.label()
                ),
                p,
            )),
        );
    }
    if queue.len() > MAX_ROWS {
        section = section.child(caption(
            format!(
                "{} more not shown",
                format_count((queue.len() - MAX_ROWS) as u64)
            ),
            p,
        ));
    }
    section
}

/// Folders that hold the most logical bytes of developer data, largest first.
fn directories(report: &DevStorageReport, p: Palette) -> Div {
    let mut folders: Vec<&DirectoryDistribution> = report.directory_distribution.iter().collect();
    folders.sort_by(|left, right| {
        right
            .logical_size
            .cmp(&left.logical_size)
            .then_with(|| left.path.cmp(&right.path))
    });
    let mut section = div()
        .v_flex()
        .gap_1()
        .w_full()
        .child(section_heading("Directory distribution", p));
    if folders.is_empty() {
        return section.child(caption("No folders to show.".to_string(), p));
    }
    for folder in folders.iter().take(MAX_ROWS) {
        let detail = (!folder.complete).then(|| "may be incomplete".to_string());
        section = section.child(row(
            folder.path.display().to_string(),
            format_bytes(folder.logical_size),
            detail,
            p,
        ));
    }
    section
}

/// One item: its folder or file name with the size on the right, its full path beneath, and
/// the rule that matched it on hover. `key` keeps element ids apart between lists, since one
/// folder can show in several.
fn item_row(
    key: &'static str,
    item: &InsightItem,
    bytes: u64,
    p: Palette,
    handle: &Entity<Shell>,
) -> Stateful<Div> {
    let node = item.node_id;
    let handle = handle.clone();
    let name = item.path.file_name().map_or_else(
        || item.path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let reason = SharedString::from(item.reason.clone());
    div()
        .id((key, node.index()))
        .v_flex()
        .w_full()
        .tab_index(0)
        .role(Role::Button)
        .aria_label(format!(
            "Show {name} in the charts, {}, {}",
            format_bytes(bytes),
            item.path.display()
        ))
        .rounded(p.radius_sm)
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |style| style.border_color(p.focus))
        .cursor_pointer()
        .hover(|style| style.bg(p.border.opacity(0.35)))
        .on_click(move |_, _, cx| handle.update(cx, |shell, cx| shell.show_in_charts(node, cx)))
        .child(row(name, format_bytes(bytes), None, p))
        .child(caption(item.path.display().to_string(), p))
        .tooltip(move |window, cx| Tooltip::new(reason.clone()).build(window, cx))
}

/// A label that truncates, a value on the right, and an optional muted detail after it.
fn row(label: String, value: String, detail: Option<String>, p: Palette) -> Div {
    let mut line = div()
        .h_flex()
        .w_full()
        .min_h(px(22.))
        .gap_2()
        .items_center()
        .text_sm()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(label),
        )
        .child(div().flex_shrink_0().text_right().child(value));
    if let Some(detail) = detail {
        line = line.child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(detail),
        );
    }
    line
}

/// A muted line of small text under a row or a heading.
fn caption(text: String, p: Palette) -> Div {
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .text_xs()
        .text_color(p.muted_foreground)
        .child(text)
}
