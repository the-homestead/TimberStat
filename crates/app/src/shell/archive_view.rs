//! The archive browser widget body: a path field, then the open archive's folders and files.
//! Read-only. Nothing is extracted or changed from here; `timberstat-cli archive extract` does that.

use gpui_kit::component::{button::Button, input::Input, tag::Tag, *};
use gpui_kit::*;
use timberstat_archive::browse::{Row, breadcrumbs, ratio_label};

use super::{
    Shell,
    archive_state::Loaded,
    widgets::{Palette, bytes_or_na},
};
use crate::scan::format_count;

/// Rows drawn per folder before the list stops. The header still counts every entry.
const MAX_ROWS: usize = 500;

/// The widget body for the current archive state.
pub(super) fn body(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Div {
    let ui = &shell.archive;
    let mut column = div()
        .v_flex()
        .gap_3()
        .child(path_row(shell, handle.clone()));
    if let Some(path) = &ui.reading {
        column = column.child(note(
            format!("Reading {}…", path.display()),
            p.muted_foreground,
        ));
    } else if let Some(error) = &ui.error {
        column = column.child(note(error.clone(), p.danger));
    }
    match &ui.loaded {
        Some(loaded) => column.child(listing(loaded, &ui.dir, p, handle)),
        None if ui.reading.is_none() && ui.error.is_none() => column.child(hint(p)),
        None => column,
    }
}

/// The path field and its Open button. The field is created from the render loop.
fn path_row(shell: &Shell, handle: Entity<Shell>) -> Div {
    let field = match shell.archive.input.as_ref() {
        Some(input) => div()
            .flex_1()
            .min_w(px(120.))
            .child(Input::new(input).small().cleanable(true)),
        None => div().flex_1(),
    };
    div().h_flex().gap_2().items_center().child(field).child(
        Button::new("archive-open")
            .outline()
            .label("Open")
            .on_click(move |_, _, cx| {
                handle.update(cx, |shell, cx| shell.open_archive_from_field(cx));
            }),
    )
}

fn hint(p: Palette) -> Div {
    note(
        "Type an archive path and press Enter. Nothing is extracted or changed. \
         Listing needs an installed handler (7-Zip, tar, unzip, ...); \
         `timberstat-cli archive handlers` shows what this host has.",
        p.muted_foreground,
    )
}

fn note(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().text_sm().text_color(color).child(text.into())
}

/// Header, breadcrumbs, then the rows of the folder on show.
fn listing(loaded: &Loaded, dir: &str, p: Palette, handle: Entity<Shell>) -> Div {
    let mut sheet = div()
        .v_flex()
        .gap_3()
        .child(header(loaded, p))
        .child(crumbs(dir, p, handle.clone()));
    let rows = loaded.tree.children(dir);
    if rows.is_empty() {
        return sheet.child(note("This folder is empty.", p.muted_foreground));
    }
    let mut list = div().v_flex().gap_1();
    for (index, row) in rows.iter().take(MAX_ROWS).enumerate() {
        list = list.child(entry_row(index, row, p, handle.clone()));
    }
    sheet = sheet.child(list);
    if rows.len() > MAX_ROWS {
        sheet = sheet.child(note(
            format!(
                "{} more not shown",
                format_count((rows.len() - MAX_ROWS) as u64)
            ),
            p.muted_foreground,
        ));
    }
    sheet
}

/// Archive name, format, entry counts and the whole-archive size and ratio.
fn header(loaded: &Loaded, p: Palette) -> Div {
    let tree = &loaded.tree;
    let name = loaded
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let counts = format!(
        "{} files, {} folders",
        format_count(tree.file_count() as u64),
        format_count(tree.folder_count() as u64)
    );
    let original = loaded.total_original.or(tree.total_size());
    let packed = loaded.total_compressed.or(tree.total_packed());
    let totals = format!(
        "Original {}  ·  packed {}  ·  ratio {}",
        bytes_or_na(original),
        bytes_or_na(packed),
        ratio_label(packed, original)
    );
    div()
        .v_flex()
        .gap_1()
        .child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .child(div().text_sm().truncate().child(name))
                .child(Tag::secondary().child(loaded.format)),
        )
        .child(div().text_xs().text_color(p.muted_foreground).child(counts))
        .child(div().text_xs().text_color(p.muted_foreground).child(totals))
}

/// Clickable path from the archive root down to the folder on show. The last step is not a link.
fn crumbs(dir: &str, p: Palette, handle: Entity<Shell>) -> Div {
    let steps = breadcrumbs(dir);
    let last = steps.len() - 1;
    let mut row = div().h_flex().gap_1().items_center().flex_wrap();
    for (index, crumb) in steps.into_iter().enumerate() {
        let chip = div()
            .id(("archive-crumb", index))
            .px_1()
            .rounded_sm()
            .text_sm();
        let chip = if index == last {
            chip.text_color(p.foreground).child(crumb.label)
        } else {
            let target = crumb.path;
            chip.text_color(p.muted_foreground)
                .cursor_pointer()
                .hover(|style| style.bg(p.surface))
                .on_click({
                    let handle = handle.clone();
                    move |_, _, cx| {
                        let target = target.clone();
                        handle.update(cx, |shell, cx| shell.archive_go_to(target, cx));
                    }
                })
                .child(crumb.label)
        };
        row = row.child(chip);
        if index != last {
            row = row.child(div().text_xs().text_color(p.muted_foreground).child("/"));
        }
    }
    row
}

/// One child of the folder: a folder (clickable, opens it) or a file, with size, packed size and
/// the packed-over-original ratio.
fn entry_row(index: usize, row: &Row, p: Palette, handle: Entity<Shell>) -> Stateful<Div> {
    let mut name = if row.is_dir {
        format!("{}/", row.name)
    } else {
        row.name.clone()
    };
    if row.is_dir && row.items > 0 {
        name.push_str(&format!("  ({} items)", format_count(row.items as u64)));
    }
    if row.encrypted {
        name.push_str("  · encrypted");
    }
    let element = div()
        .id(("archive-row", index))
        .h_flex()
        .w_full()
        .gap_2()
        .px_2()
        .py_1()
        .rounded_sm()
        .border_1()
        .border_color(p.border)
        .text_sm()
        .child(div().flex_1().truncate().child(name))
        .child(cell(bytes_or_na(row.size), 96., p))
        .child(cell(bytes_or_na(row.packed), 96., p))
        .child(cell(ratio_label(row.packed, row.size), 56., p));
    if row.is_dir {
        let target = row.path.clone();
        element
            .cursor_pointer()
            .hover(|style| style.bg(p.surface))
            .on_click(move |_, _, cx| {
                let target = target.clone();
                handle.update(cx, |shell, cx| shell.archive_go_to(target, cx));
            })
    } else {
        element
    }
}

fn cell(text: String, width: f32, p: Palette) -> Div {
    div()
        .w(px(width))
        .text_right()
        .text_color(p.muted_foreground)
        .child(text)
}
