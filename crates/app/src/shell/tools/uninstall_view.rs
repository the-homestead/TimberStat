//! The Uninstall programs window: a list to sort, filter and search on the left, and a panel on
//! the right that shows only the step the chosen program is at.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::Input,
    scroll::{ScrollableElement, Scrollbar},
    spinner::Spinner,
    tag::Tag,
    tooltip::Tooltip,
    *,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use timberstat_uninstall::{Confidence, InstalledApp, Leftover};

use super::Shell;
use super::uninstall::{Column, Filter, Listed, Mode, ProgramEntry, Stage, UninstallUi};
use crate::scan::format_bytes;
use crate::shell::{fileops_ui::dialog_frame_sized, widgets::Palette};

const ROW_PX: f32 = 48.;
const LEFTOVER_ROW_PX: f32 = 44.;
const SIZE_PX: f32 = 84.;
const DATE_PX: f32 = 80.;
/// Room at the right edge of a row, so the scroll bar never covers its text.
const SCROLLBAR_PX: f32 = 18.;
/// The widest the dialog gets, and the space it leaves around itself in a small window.
const DIALOG_PX: f32 = 1040.;
const MARGIN_PX: f32 = 24.;
/// The tallest the list and the panel get, and what the frame around them takes.
const CONTENT_PX: f32 = 580.;
const FRAME_PX: f32 = 150.;
/// A dialog narrower than this leaves out the Installed column, so names stay readable.
const NARROW_PX: f32 = 860.;
const UNKNOWN: &str = "Unknown";

pub(super) fn dialog(ui: &UninstallUi, p: Palette, handle: Entity<Shell>) -> Div {
    let title = "Uninstall programs";
    let width = (f32::from(ui.room.width) - MARGIN_PX).min(DIALOG_PX);
    let height = (f32::from(ui.room.height) - FRAME_PX).clamp(200., CONTENT_PX);
    let close = div().h_flex().justify_end().child(
        Button::new("uninstall-close")
            .outline()
            .label("Close")
            .on_click({
                let handle = handle.clone();
                move |_, _, cx| handle.update(cx, |shell, cx| shell.close_tool(cx))
            }),
    );
    let Some(programs) = ui.programs.clone() else {
        let body = div()
            .v_flex()
            .gap_3()
            .child(waiting("Listing installed programs…".into()))
            .child(close);
        return dialog_frame_sized(title, Tag::secondary().child("Reading"), body, p, width);
    };
    let tag = Tag::secondary().child(format!("{} programs", programs.len()));
    let narrow = width < NARROW_PX;
    let body = div()
        .v_flex()
        .gap_3()
        .child(
            div()
                .h_flex()
                .items_start()
                .gap_4()
                .h(px(height))
                .child(program_list(ui, programs, narrow, p, handle.clone()))
                .child(
                    div()
                        .id("uninstall-panel")
                        .w(relative(if narrow { 0.45 } else { 0.4 }))
                        .flex_none()
                        .h_full()
                        .rounded(p.radius)
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .child(panel(ui, p, handle)),
                ),
        )
        .child(close);
    dialog_frame_sized(title, tag, body, p, width)
}

/// Search, filters, column titles and the programs.
fn program_list(
    ui: &UninstallUi,
    programs: Arc<Vec<ProgramEntry>>,
    narrow: bool,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let rows = ui.rows();
    let count = rows.len();
    let selected = ui.selected;
    let spoken = match selected.and_then(|index| rows.iter().position(|&row| row == index)) {
        Some(at) => {
            let entry = &programs[rows[at]];
            format!(
                "Installed programs. {} of {count}: {}, {}, size {}, installed {}.",
                at + 1,
                entry.title,
                detail(&entry.app, entry.missing.is_some()),
                size_text(entry.bytes),
                entry.installed.as_deref().unwrap_or(UNKNOWN)
            )
        }
        None => {
            "Installed programs. Up and Down choose a program, Enter goes to its buttons.".into()
        }
    };
    let search = match ui.search.as_ref() {
        Some(input) => Input::new(input).small().cleanable(true).into_any_element(),
        None => div().h(px(28.)).into_any_element(),
    };
    let refresh = handle.clone();
    let mut filters = div().h_flex().flex_wrap().gap_1();
    for filter in Filter::ALL {
        let label = filter_label(filter);
        let matching = programs.iter().filter(|entry| filter.shows(entry)).count();
        let active = ui.filter == filter;
        let pick = handle.clone();
        let button = Button::new(label)
            .xsmall()
            .label(format!("{label} {matching}"))
            .toggled(active)
            .on_click(move |_, _, cx| {
                pick.update(cx, |shell, cx| shell.filter_uninstall(filter, cx))
            });
        filters = filters.child(if active {
            button.primary()
        } else {
            button.outline()
        });
    }
    let title = |column, width| column_title(ui, column, width, handle.clone());
    let header = div()
        .h_flex()
        .flex_none()
        .items_center()
        .gap_2()
        .pl_2()
        .pr(px(SCROLLBAR_PX))
        .child(div().flex_1().min_w_0().child(title(Column::Name, None)))
        .child(title(Column::Size, Some(SIZE_PX)))
        .when(!narrow, |header| {
            header.child(title(Column::Installed, Some(DATE_PX)))
        });

    let keys = handle.clone();
    let list = uniform_list("uninstall-programs", count, move |range, _, _| {
        range
            .map(|at| {
                let index = rows[at];
                program_row(
                    index,
                    &programs[index],
                    selected == Some(index),
                    narrow,
                    p,
                    handle.clone(),
                )
            })
            .collect::<Vec<_>>()
    })
    .track_scroll(&ui.programs_scroll)
    .size_full();

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .v_flex()
        .gap_2()
        .child(
            div()
                .h_flex()
                .flex_none()
                .gap_2()
                .child(div().flex_1().min_w_0().child(search))
                .child(
                    Button::new("uninstall-refresh")
                        .outline()
                        .small()
                        .label("Refresh")
                        .loading(ui.refreshing)
                        .disabled(ui.busy())
                        .on_click(move |_, _, cx| {
                            refresh.update(cx, |shell, cx| shell.refresh_uninstall_list(cx))
                        }),
                ),
        )
        .child(filters)
        .child(header)
        .child(
            div()
                .id("uninstall-list")
                .relative()
                .flex_1()
                .min_h_0()
                .tab_index(0)
                .role(Role::Group)
                .aria_label(spoken)
                .rounded(p.radius)
                .border_1()
                .border_color(p.border)
                .focus_visible(move |style| style.border_color(p.focus))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = event.keystroke.key.as_str();
                    if key == "enter" {
                        // On to the panel's first button. Enter alone never removes anything.
                        window.focus_next(cx);
                        cx.stop_propagation();
                    } else if keys.update(cx, |shell, cx| shell.uninstall_key(key, cx)) {
                        cx.stop_propagation();
                    }
                })
                .map(|frame| {
                    if count == 0 {
                        frame.child(div().p_3().text_sm().text_color(p.muted_foreground).child(
                            if ui.query.trim().is_empty() {
                                "No programs of this kind.".to_string()
                            } else {
                                format!("No programs match “{}”.", ui.query.trim())
                            },
                        ))
                    } else {
                        frame.child(list).child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(Scrollbar::vertical(&ui.programs_scroll)),
                        )
                    }
                }),
        )
}

fn filter_label(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "All",
        Filter::Desktop => "Desktop",
        Filter::Store => "Store apps",
        Filter::Broken => "Broken entries",
    }
}

/// A column title that sorts by that column, and turns the order around when it already does.
fn column_title(
    ui: &UninstallUi,
    column: Column,
    width: Option<f32>,
    handle: Entity<Shell>,
) -> Div {
    let (id, label) = match column {
        Column::Name => ("uninstall-by-name", "Name"),
        Column::Size => ("uninstall-by-size", "Size"),
        Column::Installed => ("uninstall-by-date", "Installed"),
    };
    let active = ui.column == column;
    let order = match (column, ui.descending) {
        (Column::Name, false) => "A to Z",
        (Column::Name, true) => "Z to A",
        (Column::Size, true) => "largest first",
        (Column::Size, false) => "smallest first",
        (Column::Installed, true) => "newest first",
        (Column::Installed, false) => "oldest first",
    };
    let button = Button::new(id)
        .ghost()
        .xsmall()
        .label(match (active, ui.descending) {
            (true, true) => format!("{label} ▾"),
            (true, false) => format!("{label} ▴"),
            (false, _) => label.to_string(),
        })
        .accessibility_label(if active {
            format!("Sort by {label}, now {order}")
        } else {
            format!("Sort by {label}")
        })
        .toggled(active)
        .on_click(move |_, _, cx| handle.update(cx, |shell, cx| shell.sort_uninstall(column, cx)));
    match width {
        Some(width) => div()
            .w(px(width))
            .flex_none()
            .h_flex()
            .justify_end()
            .child(button),
        None => div().h_flex().child(button),
    }
}

fn program_row(
    index: usize,
    entry: &ProgramEntry,
    selected: bool,
    narrow: bool,
    p: Palette,
    handle: Entity<Shell>,
) -> Stateful<Div> {
    let cell = |width: f32, text: String, known: bool| {
        div()
            .w(px(width))
            .flex_none()
            .text_right()
            .text_xs()
            .when(!known, |cell| cell.text_color(p.muted_foreground))
            .child(text)
    };
    div()
        .id(("uninstall-program", index))
        .h(px(ROW_PX))
        .w_full()
        .pl_2()
        .pr(px(SCROLLBAR_PX))
        .h_flex()
        .gap_2()
        .items_center()
        .rounded(p.radius_sm)
        .border_1()
        .border_color(if selected {
            p.foreground
        } else {
            gpui_kit::transparent_black()
        })
        .when(selected, |row| row.bg(p.border.opacity(0.5)))
        .cursor_pointer()
        .hover(|style| style.bg(p.border.opacity(0.35)))
        .on_click(move |_, _, cx| {
            handle.update(cx, |shell, cx| shell.select_uninstall_app(index, cx))
        })
        .child(program_icon(entry.icon.clone(), &entry.title, 28., p))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .v_flex()
                .child(div().text_sm().truncate().child(entry.title.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .child(detail(&entry.app, entry.missing.is_some())),
                ),
        )
        .child(cell(SIZE_PX, size_text(entry.bytes), entry.bytes.is_some()))
        .when(!narrow, |row| {
            row.child(cell(
                DATE_PX,
                entry.installed.clone().unwrap_or_else(|| UNKNOWN.into()),
                entry.installed.is_some(),
            ))
        })
}

/// The program's icon, or its first letter when it has none.
fn program_icon(icon: Option<Arc<Image>>, title: &str, side: f32, p: Palette) -> AnyElement {
    if let Some(image) = icon {
        return img(image).size(px(side)).flex_none().into_any_element();
    }
    let letter: String = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    div()
        .size(px(side))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(p.radius_sm)
        .bg(p.border.opacity(0.5))
        .text_color(p.muted_foreground)
        .text_size(px(side * 0.45))
        .font_weight(FontWeight::SEMIBOLD)
        .child(letter)
        .into_any_element()
}

fn size_text(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| UNKNOWN.to_string(), format_bytes)
}

/// The line under a program's name.
fn detail(app: &InstalledApp, missing: bool) -> String {
    let mut parts = Vec::new();
    if missing {
        parts.push("Uninstaller missing");
    }
    if app.is_store_app() {
        // A package's publisher is a certificate subject, not a name.
        parts.push("Store app");
    } else if !app.publisher.is_empty() {
        parts.push(&app.publisher);
    }
    if !app.version.is_empty() {
        parts.push(&app.version);
    }
    parts.join("  ·  ")
}

fn panel(ui: &UninstallUi, p: Palette, handle: Entity<Shell>) -> AnyElement {
    let frame = div().size_full().v_flex().gap_3().p_4();
    let Some(app) = ui.current.as_ref() else {
        return frame
            .child(heading("Choose a program"))
            .child(quiet(
                "Pick a program in the list to see how it can be removed.",
                p,
            ))
            .children(note(ui, p))
            .into_any_element();
    };
    let frame = frame.child(program_header(ui, app, p));
    match ui.stage() {
        Stage::Pick | Stage::Ready => div()
            .id("uninstall-ready")
            .size_full()
            .overflow_y_scrollbar()
            .child(ready(ui, app, frame.h_auto(), p, handle))
            .into_any_element(),
        Stage::Working => frame.child(progress(ui, handle)).into_any_element(),
        Stage::Review => review(ui, frame, p, handle).into_any_element(),
    }
}

fn program_header(ui: &UninstallUi, app: &InstalledApp, p: Palette) -> Div {
    let title = app.title();
    div()
        .h_flex()
        .flex_none()
        .gap_3()
        .items_center()
        .child(program_icon(ui.current_icon.clone(), &title, 40., p))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .v_flex()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .child(detail(app, ui.current_missing.is_some())),
                ),
        )
}

/// Before anything has run: the facts, one main button, and the quieter ways on.
fn ready(
    ui: &UninstallUi,
    app: &InstalledApp,
    frame: Div,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let entry = ui
        .selected
        .and_then(|index| ui.programs.as_ref()?.get(index));
    let bytes = entry.and_then(|entry| entry.bytes);
    let installed = entry.and_then(|entry| entry.installed.clone());
    let mut facts = div()
        .v_flex()
        .gap_1()
        .child(fact("Size", size_text(bytes), p))
        .child(fact(
            "Installed",
            installed.unwrap_or_else(|| UNKNOWN.into()),
            p,
        ));
    if app.is_store_app() {
        facts = facts.child(fact("Package", app.name.clone(), p));
    } else if let Some(path) = &app.install_location {
        facts = facts.child(fact("Folder", path.display().to_string(), p));
    }
    let run = handle.clone();
    let main = |id: &'static str, label: &'static str| {
        Button::new(id)
            .primary()
            .w_full()
            .label(label)
            .disabled(ui.busy())
    };
    if app.is_store_app() {
        return frame
            .child(facts)
            .child(
                main("uninstall-store", "Remove app").on_click(move |_, _, cx| {
                    run.update(cx, |shell, cx| shell.start_store_removal(cx))
                }),
            )
            .child(quiet(
                "Removes the app right away, for your Windows account only.",
                p,
            ))
            .children(note(ui, p));
    }

    let missing = ui.current_missing.as_ref();
    let force = ui.mode == Mode::Force;
    let (label, explain) = if force {
        (
            "Force remove and review",
            "Skips the program's own uninstaller and lists its entries and files for you to remove. Use it only when the uninstaller is broken or missing: the program's own cleanup will not run.",
        )
    } else {
        (
            "Uninstall and review",
            "Runs the program's own uninstaller, then lists what it left behind. No leftovers are deleted until you choose them.",
        )
    };
    let folder = app.install_location.clone();
    let switch = handle;
    frame
        .child(facts)
        .children(missing.map(|reason| {
            warning_box(
                format!("{reason} Windows still lists the program, but there is nothing to run. Force removal clears its entry and what is left of it."),
                p,
            )
        }))
        .child(main("uninstall-run", label).on_click(move |_, _, cx| {
            run.update(cx, |shell, cx| shell.start_uninstall_scan(cx))
        }))
        .child(quiet(explain, p))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_1()
                .pt_2()
                .border_t_1()
                .border_color(p.border)
                .children(folder.map(|folder| {
                    Button::new("uninstall-folder")
                        .ghost()
                        .small()
                        .label("Open its folder")
                        .on_click(move |_, _, _| {
                            // `open_folder` makes a missing folder, which would leave one behind.
                            if folder.is_dir()
                                && let Err(error) = crate::open::open_folder(&folder)
                            {
                                tracing::error!(%error, "could not open the install folder");
                            }
                        })
                }))
                .when(missing.is_none(), |row| {
                    let (label, mode) = if force {
                        ("Back to the normal uninstall", Mode::Clean)
                    } else {
                        ("Uninstaller broken? Force removal", Mode::Force)
                    };
                    row.child(
                        Button::new("uninstall-mode")
                            .ghost()
                            .small()
                            .label(label)
                            .on_click(move |_, _, cx| {
                                switch.update(cx, |shell, cx| shell.set_uninstall_mode(mode, cx))
                            }),
                    )
                }),
        )
}

/// Spinner and phase text while a job runs, with Skip waiting while an uninstaller is watched.
fn progress(ui: &UninstallUi, handle: Entity<Shell>) -> Div {
    let text = ui
        .status
        .as_ref()
        .and_then(|status| status.lock().ok().map(|text| text.clone()))
        .unwrap_or_default();
    div()
        .v_flex()
        .gap_3()
        .child(waiting(text))
        .children(ui.skip.clone().map(|skip| {
            Button::new("uninstall-skip-wait")
                .outline()
                .w_full()
                .label("Skip waiting")
                .disabled(skip.load(Ordering::Relaxed))
                .on_click(move |_, _, cx| {
                    skip.store(true, Ordering::Relaxed);
                    handle.update(cx, |_, cx| cx.notify());
                })
        }))
}

/// What the panel says once the scan has run: a headline, a sentence, and whether to warn.
/// An uninstaller can finish without removing anything, for example when it was cancelled.
pub(super) fn verdict(
    listed: Listed,
    mode: Mode,
    leftovers: usize,
) -> (&'static str, &'static str, bool) {
    match (listed, mode, leftovers) {
        (Listed::Checking, ..) => ("Checking the program list…", "", false),
        (Listed::Gone, _, 0) => ("Removed", "Nothing is left to clean up.", false),
        (Listed::Gone, ..) => (
            "Removed, with leftovers",
            "Choose what else goes. Items marked Review start unticked.",
            false,
        ),
        (Listed::Still, Mode::Clean, 0) => (
            "Still installed",
            "Windows still lists this program. Its uninstaller may have been cancelled.",
            true,
        ),
        (Listed::Still, Mode::Clean, _) => (
            "Still installed",
            "Windows still lists this program, so these items may still be in use. Its uninstaller may have been cancelled.",
            true,
        ),
        (Listed::Still, Mode::Force, 0) => (
            "Nothing to remove",
            "Windows still lists this program, but no files or entries of it could be matched.",
            true,
        ),
        (Listed::Still, Mode::Force, _) => (
            "Ready to remove",
            "Nothing has been deleted yet. Items marked Review start unticked.",
            false,
        ),
    }
}

fn review(ui: &UninstallUi, frame: Div, p: Palette, handle: Entity<Shell>) -> Div {
    let leftovers = ui.leftovers.clone().unwrap_or_default();
    let listed = ui.listed();
    let (title, text, warn) = verdict(listed, ui.mode, leftovers.len());
    let retry = (listed == Listed::Still && ui.mode == Mode::Clean).then(|| {
        let run = handle.clone();
        Button::new("uninstall-retry")
            .primary()
            .w_full()
            .label("Run the uninstaller again")
            .on_click(move |_, _, cx| run.update(cx, |shell, cx| shell.start_uninstall_scan(cx)))
    });
    let offer_retry = retry.is_some();
    let frame = frame
        .child(
            div()
                .flex_none()
                .v_flex()
                .gap_1()
                .child(heading(title))
                .when(!text.is_empty(), |block| {
                    block.child(if warn {
                        warning_box(text.to_string(), p)
                    } else {
                        quiet(text, p)
                    })
                }),
        )
        .children(note(ui, p))
        .children(retry);
    if leftovers.is_empty() {
        return frame;
    }

    let ticked = ui.ticked.iter().filter(|on| **on).count();
    let bytes: u64 = leftovers
        .iter()
        .zip(&ui.ticked)
        .filter(|(_, on)| **on)
        .map(|(item, _)| item.size_bytes)
        .sum();
    let remove = handle.clone();
    let button = Button::new("uninstall-remove")
        .w_full()
        .label(match (ticked, bytes) {
            (0, _) => "Choose items to remove".to_string(),
            (1, 0) => "Remove 1 item".to_string(),
            (1, bytes) => format!("Remove 1 item ({})", format_bytes(bytes)),
            (count, 0) => format!("Remove {count} items"),
            (count, bytes) => format!("Remove {count} items ({})", format_bytes(bytes)),
        })
        .disabled(ticked == 0 || ui.busy())
        .on_click(move |_, _, cx| remove.update(cx, |shell, cx| shell.remove_ticked_leftovers(cx)));
    let ticks = ui.ticked.clone();
    let count = leftovers.len();
    let list = uniform_list("uninstall-leftovers", count, move |range, _, _| {
        range
            .map(|index| {
                let on = ticks.get(index).copied().unwrap_or(false);
                leftover_row(index, &leftovers[index], on, p, handle.clone())
            })
            .collect::<Vec<_>>()
    })
    .track_scroll(&ui.leftovers_scroll)
    .size_full();
    frame
        .child(
            div()
                .relative()
                .flex_1()
                .min_h(px(LEFTOVER_ROW_PX * 2.))
                .rounded(p.radius)
                .border_1()
                .border_color(p.border)
                .child(list)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(Scrollbar::vertical(&ui.leftovers_scroll)),
                ),
        )
        .child(
            div()
                .flex_none()
                .v_flex()
                .gap_2()
                .child(quiet(
                    "Files go to the Recycle Bin. Registry keys are backed up first.",
                    p,
                ))
                .child(if offer_retry {
                    button.outline()
                } else {
                    button.primary()
                }),
        )
}

/// The last part of a path or registry location, and what comes before it.
pub(super) fn split_location(path: &str) -> (&str, &str) {
    match path.rfind(['\\', '/']) {
        Some(at) if at + 1 < path.len() => (&path[at + 1..], &path[..at]),
        _ => (path, ""),
    }
}

fn leftover_row(
    index: usize,
    item: &Leftover,
    ticked: bool,
    p: Palette,
    handle: Entity<Shell>,
) -> Stateful<Div> {
    let path = item.display_path();
    let (name, folder) = split_location(&path);
    let (tag, color) = match item.confidence {
        Confidence::Certain => ("Certain", p.foreground),
        Confidence::Likely => ("Likely", p.muted_foreground),
        Confidence::Review => ("Review", p.foreground),
    };
    let full = SharedString::from(path.clone());
    div()
        .id(("uninstall-leftover-row", index))
        .h(px(LEFTOVER_ROW_PX))
        .w_full()
        .pl_2()
        .pr(px(SCROLLBAR_PX))
        .h_flex()
        .gap_2()
        .items_center()
        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
        .child(
            Checkbox::new(("uninstall-leftover", index))
                .checked(ticked)
                .accessibility_label(format!("{}, {tag}", item.label))
                .on_click(move |on, _, cx| {
                    let on = *on;
                    handle.update(cx, |shell, cx| shell.tick_uninstall_leftover(index, on, cx))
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
                .flex_none()
                .v_flex()
                .items_end()
                .text_xs()
                .child(div().text_color(color).child(tag))
                .when(item.size_bytes > 0, |cell| {
                    cell.child(
                        div()
                            .text_color(p.muted_foreground)
                            .child(format_bytes(item.size_bytes)),
                    )
                }),
        )
}

/// The outcome of the last action, when there is one.
fn note(ui: &UninstallUi, p: Palette) -> Option<Div> {
    let (ok, text) = ui.note.as_ref()?;
    Some(if *ok {
        div().flex_none().text_sm().child(text.clone())
    } else {
        warning_box(text.clone(), p)
    })
}

/// A warning border around plain text: the warning color itself is too light to read on white.
fn warning_box(text: String, p: Palette) -> Div {
    div()
        .flex_none()
        .p_2()
        .rounded(p.radius)
        .border_1()
        .border_color(p.warning)
        .text_xs()
        .child(text)
}

fn waiting(text: String) -> Div {
    div()
        .h_flex()
        .gap_2()
        .items_center()
        .child(Spinner::new())
        .child(div().flex_1().min_w_0().text_sm().child(text))
}

fn heading(text: &'static str) -> Div {
    div()
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn quiet(text: &'static str, p: Palette) -> Div {
    div()
        .flex_none()
        .text_xs()
        .text_color(p.muted_foreground)
        .child(text)
}

fn fact(label: &'static str, value: String, p: Palette) -> Stateful<Div> {
    let full = SharedString::from(value.clone());
    div()
        .id(label)
        .h_flex()
        .gap_2()
        .text_xs()
        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
        .child(
            div()
                .w(px(60.))
                .flex_none()
                .text_color(p.muted_foreground)
                .child(label),
        )
        .child(div().flex_1().min_w_0().truncate().child(value))
}
