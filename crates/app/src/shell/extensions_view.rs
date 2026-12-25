//! The Extensions widget: the file types under the focused folder, largest first. Each row has a
//! color swatch, a share bar, its size and its file count. A click or Enter on a row searches for
//! its files, so the charts dim everything else; the same again clears the search.

use gpui_kit::component::{tooltip::Tooltip, *};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Shell, empty_state, views, widgets::*};
use crate::{
    extensions::ExtensionTotal,
    scan::{format_bytes, format_count},
};
use timberstat_core::workspace::WidgetKind;

/// Rows drawn before the list stops. The rest are counted in one line below it.
const MAX_ROWS: usize = 40;

/// The widget body for the focused folder.
pub(super) fn body(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    if shell.tree.is_none() {
        return empty_state::no_tree(WidgetKind::Extensions, shell.is_scanning());
    }
    // Cached on Shell. Walking the focused subtree here would run on every frame.
    let rows = shell.extension_totals.clone();
    if rows.is_empty() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(message_block(
                "No files here",
                "The focused folder holds no files.",
                p,
            ));
    }
    let total: u64 = rows.iter().map(|row| row.bytes).sum();
    let mut list = div().v_flex().gap_1().w_full().child(
        div()
            .text_xs()
            .text_color(p.muted_foreground)
            .child(format!(
                "{} file types · {}",
                rows.len(),
                format_bytes(total)
            )),
    );
    for (index, row) in rows.iter().take(MAX_ROWS).enumerate() {
        let line = row_line(index, row, total, p);
        list = list.child(match row.query() {
            Some(query) => {
                let on = shell.query.text().trim() == query;
                highlight_row(index, row, query, on, line, p, handle.clone()).into_any_element()
            }
            None => line.into_any_element(),
        });
    }
    if rows.len() > MAX_ROWS {
        list = list.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!(
                    "{} more file types not shown",
                    rows.len() - MAX_ROWS
                )),
        );
    }
    list
}

/// Makes `line` the button that highlights the files of `row`.
fn highlight_row(
    index: usize,
    row: &ExtensionTotal,
    query: String,
    on: bool,
    line: Div,
    p: Palette,
    handle: Entity<Shell>,
) -> Stateful<Div> {
    let name = name(row);
    let hint = if on {
        "Show all files again".to_string()
    } else {
        format!("Highlight {name} files in the charts")
    };
    let label = format!(
        "Highlight {name} files, {}, {}",
        format_bytes(row.bytes),
        files(row)
    );
    line.id(("extension", index))
        .tab_index(0)
        .role(Role::Button)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .rounded(p.radius_sm)
        .border_1()
        .border_color(if on {
            p.foreground
        } else {
            gpui_kit::transparent_black()
        })
        .when(on, |row| row.bg(p.border.opacity(0.5)))
        .focus_visible(move |style| style.border_color(p.focus))
        .cursor_pointer()
        .hover(|style| style.bg(p.border.opacity(0.35)))
        .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
        .on_click(move |_, window, cx| {
            handle.update(cx, |shell, cx| shell.toggle_highlight(&query, window, cx));
        })
}

fn name(row: &ExtensionTotal) -> String {
    if row.extension.is_empty() {
        "(no extension)".to_string()
    } else {
        format!(".{}", row.extension)
    }
}

fn files(row: &ExtensionTotal) -> String {
    if row.files == 1 {
        "1 file".to_string()
    } else {
        format!("{} files", format_count(row.files))
    }
}

/// One extension: swatch, name, share bar, size and file count.
fn row_line(index: usize, row: &ExtensionTotal, total: u64, p: Palette) -> Div {
    let share = if total > 0 {
        row.bytes as f32 / total as f32
    } else {
        0.0
    };
    let color = views::slot_color(index, false, p);
    div()
        .h_flex()
        .h(px(22.))
        .gap_2()
        .px_1()
        .items_center()
        .text_sm()
        .child(
            div()
                .size(px(10.))
                .flex_shrink_0()
                .rounded(p.radius_sm)
                .bg(color),
        )
        .child(div().w(px(96.)).min_w_0().truncate().child(name(row)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(8.))
                .rounded(p.radius_sm)
                .bg(p.background)
                .child(
                    div()
                        .h_full()
                        .rounded(p.radius_sm)
                        .w(relative(share))
                        .bg(color),
                ),
        )
        .child(
            div()
                .w(px(84.))
                .flex_shrink_0()
                .text_right()
                .child(format_bytes(row.bytes)),
        )
        .child(
            div()
                .w(px(72.))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(files(row)),
        )
}
