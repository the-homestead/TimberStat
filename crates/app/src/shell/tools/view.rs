//! Dialogs for the tools: Properties, a running or finished job, the archive password and
//! overwrite prompts, and Recycle Bin restore.

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::Input,
    scroll::*,
    tag::Tag,
    tooltip::Tooltip,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_archive::OverwritePolicy;
use timberstat_fileops::BinItem;
use timberstat_hashing::Algorithm;

use super::{Job, Prompt, Shell, properties::Props, restore, uninstall_view::split_location};
use crate::shell::{
    fileops_ui::dialog_frame,
    widgets::{Palette, message_block},
};

/// Lines listed in a result before the rest are counted.
const LINES_SHOWN: usize = 200;
/// A Restore row and its date column, and the room that keeps the scroll bar off the text.
const ROW_PX: f32 = 48.;
const DELETED_PX: f32 = 112.;
const SCROLLBAR_PX: f32 = 18.;

pub(in crate::shell) fn overlay(shell: &Shell, p: Palette, handle: Entity<Shell>) -> Option<Div> {
    let tools = &shell.tools;
    if let Some(prompt) = &tools.prompt {
        return Some(prompt_dialog(prompt, p, handle));
    }
    if let Some(job) = &tools.job {
        return Some(job_dialog(job, p, handle));
    }
    if let Some(ui) = &tools.restore {
        return Some(restore_dialog(ui, p, handle));
    }
    if let Some(ui) = &tools.uninstall {
        return Some(super::uninstall_view::dialog(ui, p, handle));
    }
    tools
        .props
        .as_ref()
        .map(|props| props_dialog(props, p, handle))
}

fn close_button(id: &'static str, label: &'static str, handle: Entity<Shell>) -> Button {
    Button::new(id)
        .outline()
        .label(label)
        .on_click(move |_, _, cx| handle.update(cx, |shell, cx| shell.close_tool(cx)))
}

fn buttons(children: Vec<Button>) -> Div {
    div().h_flex().justify_end().gap_2().children(children)
}

fn scroll_list(lines: Vec<String>, height: f32, p: Palette) -> Div {
    let extra = lines.len().saturating_sub(LINES_SHOWN);
    let mut list = div().v_flex().gap_1().p_2();
    for line in lines.into_iter().take(LINES_SHOWN) {
        list = list.child(div().text_xs().child(line));
    }
    if extra > 0 {
        list = list.child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(format!("… and {extra} more")),
        );
    }
    div()
        .h(px(height))
        .w_full()
        .rounded(p.radius)
        .border_1()
        .border_color(p.border)
        .child(div().size_full().overflow_y_scrollbar().child(list))
}

fn job_dialog(job: &Job, p: Palette, handle: Entity<Shell>) -> Div {
    match job {
        Job::Running { title, detail, .. } => {
            let stop = handle.clone();
            let body =
                div()
                    .v_flex()
                    .gap_3()
                    .child(message_block("Working", detail, p))
                    .child(
                        gpui_kit::component::progress::Progress::new("tool-progress")
                            .loading(true)
                            .accessibility_label(title.clone()),
                    )
                    .child(buttons(vec![
                        Button::new("tool-stop").outline().label("Stop").on_click(
                            move |_, _, cx| stop.update(cx, |shell, cx| shell.stop_tool_job(cx)),
                        ),
                    ]));
            dialog_frame(title, Tag::secondary().child("Running"), body, p)
        }
        Job::Done {
            title,
            ok,
            summary,
            lines,
        } => {
            let tag = if *ok {
                Tag::success().child("Done")
            } else {
                Tag::warning().child("Check")
            };
            let mut body = div()
                .v_flex()
                .gap_3()
                .child(div().text_sm().child(summary.clone()));
            if !lines.is_empty() {
                body = body.child(scroll_list(lines.clone(), 220., p));
            }
            body = body.child(buttons(vec![close_button("tool-close", "Close", handle)]));
            dialog_frame(title, tag, body, p)
        }
    }
}

fn prompt_dialog(prompt: &Prompt, p: Palette, handle: Entity<Shell>) -> Div {
    match prompt {
        Prompt::Password {
            request,
            input,
            wrong,
        } => {
            let name = request
                .archive
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut body = div().v_flex().gap_3().child(message_block(
                &format!("{name} is encrypted"),
                "Type its password. It is kept in memory for this session only, and handed to 7-Zip \
                 on its standard input, never on a command line.",
                p,
            ));
            if *wrong {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(p.danger)
                        .child("That password did not open the archive."),
                );
            }
            if let Some(input) = input {
                body = body.child(Input::new(input).mask_toggle());
            }
            let submit = handle.clone();
            body = body.child(buttons(vec![
                close_button("archive-password-cancel", "Cancel", handle),
                Button::new("archive-password-ok")
                    .primary()
                    .label("Extract")
                    .on_click(move |_, _, cx| {
                        submit.update(cx, |shell, cx| shell.submit_archive_password(cx))
                    }),
            ]));
            dialog_frame(
                "Archive password",
                Tag::warning().child("Encrypted"),
                body,
                p,
            )
        }
        Prompt::Overwrite { request, conflicts } => {
            let lines = conflicts.iter().map(|c| c.display().to_string()).collect();
            let replace = handle.clone();
            let skip = handle.clone();
            let body = div()
                .v_flex()
                .gap_3()
                .child(message_block(
                    &format!("{} file(s) already exist in {}", conflicts.len(), request.dest.display()),
                    "Nothing has been extracted yet. Replace overwrites these files with the archive's \
                     copies. Skip keeps them and extracts only the rest.",
                    p,
                ))
                .child(scroll_list(lines, 180., p))
                .child(buttons(vec![
                    close_button("archive-overwrite-cancel", "Cancel", handle),
                    Button::new("archive-overwrite-skip")
                        .outline()
                        .label("Skip existing")
                        .on_click(move |_, _, cx| {
                            skip.update(cx, |shell, cx| shell.answer_overwrite(OverwritePolicy::Skip, cx))
                        }),
                    Button::new("archive-overwrite-replace")
                        .danger()
                        .label("Replace")
                        .on_click(move |_, _, cx| {
                            replace.update(cx, |shell, cx| {
                                shell.answer_overwrite(OverwritePolicy::Overwrite, cx)
                            })
                        }),
                ]));
            dialog_frame(
                "Replace existing files?",
                Tag::danger().child("Replace"),
                body,
                p,
            )
        }
    }
}

fn props_dialog(props: &Props, p: Palette, handle: Entity<Shell>) -> Div {
    let mut rows = div().v_flex().gap_1();
    for (label, value) in &props.rows {
        rows = rows.child(
            div()
                .h_flex()
                .gap_3()
                .child(
                    div()
                        .w(px(140.))
                        .flex_shrink_0()
                        .text_color(p.muted_foreground)
                        .child(*label),
                )
                .child(div().flex_1().min_w_0().child(value.clone())),
        );
    }
    let mut body = div().v_flex().gap_3().child(rows);
    body = body.child(checksums(props, p, handle.clone()));
    let copy_path = handle.clone();
    let path_text = props.path.display().to_string();
    body = body.child(buttons(vec![
        Button::new("props-copy-path")
            .outline()
            .label("Copy path")
            .on_click(move |_, _, cx| {
                let text = path_text.clone();
                copy_path.update(cx, |shell, cx| shell.copy_text_to_clipboard(text, cx))
            }),
        close_button("props-close", "Close", handle),
    ]));
    dialog_frame(
        &format!("Properties: {}", props.name),
        Tag::secondary().child("Read-only"),
        body,
        p,
    )
}

fn checksums(props: &Props, p: Palette, handle: Entity<Shell>) -> Div {
    let mut section = div()
        .v_flex()
        .gap_2()
        .pt_2()
        .border_t_1()
        .border_color(p.border)
        .child(div().font_weight(FontWeight::SEMIBOLD).child("Checksums"));
    if !props.is_file {
        return section.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("For a folder, use \"Create checksum manifest\" in its context menu."),
        );
    }
    let mut picks = div().h_flex().flex_wrap().gap_3();
    for algorithm in Algorithm::ALL {
        let toggle = handle.clone();
        let label = if algorithm.is_non_cryptographic() {
            format!("{} (corruption only)", algorithm.label())
        } else {
            algorithm.label().to_owned()
        };
        picks = picks.child(
            Checkbox::new(("props-algo", algorithm as usize))
                .label(label)
                .checked(props.algorithms.contains(&algorithm))
                .on_click(move |on, _, cx| {
                    let on = *on;
                    toggle.update(cx, |shell, cx| {
                        shell.toggle_props_algorithm(algorithm, on, cx)
                    })
                }),
        );
    }
    section = section.child(picks);
    let action = if props.hashing {
        let stop = handle.clone();
        Button::new("props-hash-stop")
            .outline()
            .label("Stop")
            .on_click(move |_, _, cx| stop.update(cx, |shell, cx| shell.stop_props_checksums(cx)))
    } else {
        let run = handle.clone();
        Button::new("props-hash-run")
            .primary()
            .label("Calculate")
            .disabled(props.algorithms.is_empty())
            .on_click(move |_, _, cx| run.update(cx, |shell, cx| shell.compute_props_checksums(cx)))
    };
    section = section.child(
        div()
            .h_flex()
            .gap_2()
            .items_center()
            .child(action)
            .children(props.hashing.then(|| {
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child("Reading the file once for every ticked algorithm…")
            })),
    );
    if let Some(error) = &props.hash_error {
        section = section.child(div().text_sm().text_color(p.danger).child(error.clone()));
    }
    for (index, digest) in props.digests.iter().enumerate() {
        let copy = handle.clone();
        let hex = digest.hex.clone();
        section = section.child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .w(px(80.))
                        .flex_shrink_0()
                        .text_color(p.muted_foreground)
                        .child(digest.algorithm.label()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_family("monospace")
                        .child(digest.hex.clone()),
                )
                .child(
                    Button::new(("props-copy-digest", index))
                        .ghost()
                        .label("Copy")
                        .on_click(move |_, _, cx| {
                            let hex = hex.clone();
                            copy.update(cx, |shell, cx| shell.copy_text_to_clipboard(hex, cx))
                        }),
                ),
        );
    }
    section
}

fn restore_dialog(ui: &restore::RestoreUi, p: Palette, handle: Entity<Shell>) -> Div {
    let title = format!("Restore from {}", crate::platform::TRASH_NAME);
    let Some(items) = ui.items.as_ref() else {
        let body = div()
            .v_flex()
            .gap_3()
            .child(message_block("Reading", "Listing what is in the bin…", p))
            .child(buttons(vec![close_button(
                "restore-close",
                "Close",
                handle,
            )]));
        return dialog_frame(&title, Tag::secondary().child("Reading"), body, p);
    };
    let mut body = div().v_flex().gap_3();
    if let Some(error) = &ui.error {
        body = body.child(div().text_sm().text_color(p.danger).child(error.clone()));
    }
    if let Some((ok, summary, lines)) = &ui.summary {
        let color = if *ok { p.foreground } else { p.warning };
        body = body.child(div().text_sm().text_color(color).child(summary.clone()));
        if !lines.is_empty() {
            body = body.child(scroll_list(lines.clone(), 100., p));
        }
    }
    if items.is_empty() {
        body = body.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("The bin is empty."),
        );
    } else {
        let header = div()
            .h_flex()
            .justify_between()
            .pl_2()
            .pr(px(SCROLLBAR_PX))
            .text_xs()
            .text_color(p.muted_foreground)
            .child("Name and original folder")
            .child("Deleted (UTC)");
        let mut list = div().v_flex().p_1();
        for (index, item) in items.iter().take(restore::MAX_ROWS).enumerate() {
            let on = ui.ticked.get(index).copied().unwrap_or(false);
            list = list.child(restore_row(index, item, on, p, handle.clone()));
        }
        if items.len() > restore::MAX_ROWS {
            list = list.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(format!(
                        "{} older items are not listed.",
                        items.len() - restore::MAX_ROWS
                    )),
            );
        }
        body = body.child(
            div().v_flex().gap_1().child(header).child(
                div()
                    .h(px(ROW_PX * 7.))
                    .w_full()
                    .rounded(p.radius)
                    .border_1()
                    .border_color(p.border)
                    .child(div().size_full().overflow_y_scrollbar().child(list)),
            ),
        );
    }
    let ticked = ui.ticked.iter().filter(|on| **on).count();
    let action = if ui.running.is_some() {
        let stop = handle.clone();
        Button::new("restore-stop")
            .outline()
            .label("Stop")
            .on_click(move |_, _, cx| stop.update(cx, |shell, cx| shell.stop_restore(cx)))
    } else {
        let run = handle.clone();
        Button::new("restore-run")
            .primary()
            .label(if ticked == 0 {
                "Restore".to_string()
            } else {
                format!("Restore {ticked}")
            })
            .disabled(ticked == 0)
            .on_click(move |_, _, cx| run.update(cx, |shell, cx| shell.run_restore(cx)))
    };
    body = body
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Items go back to where they were deleted from. An item whose place is taken stays in the bin."),
        )
        .child(buttons(vec![close_button("restore-close", "Close", handle), action]));
    let tag = Tag::secondary().child(format!("{} items", items.len()));
    dialog_frame(&title, tag, body, p)
}

/// One item in the bin: its name over the folder it came from, and when it was deleted. The
/// whole path is in the tooltip.
fn restore_row(
    index: usize,
    item: &BinItem,
    ticked: bool,
    p: Palette,
    handle: Entity<Shell>,
) -> Stateful<Div> {
    let path = item.original_path().display().to_string();
    let (name, folder) = split_location(&path);
    let full = SharedString::from(path.clone());
    div()
        .id(("restore-row", index))
        .h(px(ROW_PX))
        .w_full()
        .flex_none()
        .pl_2()
        .pr(px(SCROLLBAR_PX))
        .h_flex()
        .gap_2()
        .items_center()
        .rounded(p.radius_sm)
        .when(ticked, |row| row.bg(p.border.opacity(0.5)))
        .hover(|style| style.bg(p.border.opacity(0.35)))
        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
        .child(
            Checkbox::new(("restore-item", index))
                .checked(ticked)
                .accessibility_label(path.clone())
                .on_click(move |on, _, cx| {
                    let on = *on;
                    handle.update(cx, |shell, cx| shell.tick_restore(index, on, cx))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .v_flex()
                .child(div().text_sm().truncate().child(name.to_string()))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .child(folder.to_string()),
                ),
        )
        .child(
            div()
                .w(px(DELETED_PX))
                .flex_none()
                .text_right()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(deleted_at(item.time_deleted())),
        )
}

/// `2026-12-26 05:28`: the column title says it is UTC, and seconds do not help pick an item.
fn deleted_at(secs: i64) -> String {
    let mut text = crate::copy_text::format_utc(secs);
    text.truncate("YYYY-MM-DD HH:MM".len());
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_deletion_time_is_shown_to_the_minute() {
        assert_eq!(super::deleted_at(90), "1970-01-01 00:01");
    }
}
