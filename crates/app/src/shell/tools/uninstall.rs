//! Installed programs: pick one, uninstall it (or Force Removal, which skips its uninstaller),
//! then review the leftovers the deep scan finds and remove the ticked ones. Store apps are
//! removed as packages.
//!
//! Work runs on background threads. Each job writes a short status line into a shared slot, and
//! a ticker redraws the dialog while the slot is set, so the spinner and the phase text stay
//! current. Files go to the Recycle Bin; registry keys are exported first, and keys that need
//! administrator rights are removed after one UAC prompt. See the `timberstat-uninstall` crate.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::Subscription;
use gpui_kit::base::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::{ScrollableElement, Scrollbar};
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    spinner::Spinner,
    tag::Tag,
    *,
};
use gpui_kit::*;
use timberstat_uninstall::{
    Confidence, InstalledApp, Leftover, Roots, Source, app_icon_png, backup_dir, delete_leftovers,
    fold, installed_apps, remove_store_app, run_uninstaller, scan_leftovers,
};

use super::Shell;
use crate::scan::format_bytes;
use crate::shell::{fileops_ui::dialog_frame_sized, widgets::Palette};

/// Programs shown in the list before the dialog asks for a narrower search. The list itself is
/// virtualised, so this only bounds the data held in memory.
const MAX_PROGRAMS: usize = 2000;

const PROGRAM_ROW_HEIGHT: f32 = 56.;
const LEFTOVER_ROW_HEIGHT: f32 = 34.;
const PROGRAM_LIST_HEIGHT: f32 = 468.;
/// Dialog width, and the width of the right-hand panel inside it.
const DIALOG_WIDTH: f32 = 1040.;
const PANEL_WIDTH: f32 = 650.;
const LEFTOVER_LIST_HEIGHT: f32 = 230.;
/// Tallest the dialog's content may grow before it scrolls, so the Close button stays on screen.
const CONTENT_MAX_HEIGHT: f32 = 600.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Mode {
    /// Run the program's uninstaller, wait for it, then scan for leftovers.
    Clean,
    /// Skip the uninstaller and remove the program's entries and leftovers directly.
    Force,
}

/// One program in the list, with its icon when the shell has one.
pub(in crate::shell) struct ProgramEntry {
    pub app: InstalledApp,
    pub icon: Option<Arc<Image>>,
    /// Why its uninstaller cannot run, checked once when the list is read (a disconnected drive
    /// can be slow to answer, so the check never runs while drawing).
    pub missing: Option<String>,
}

pub(in crate::shell) struct UninstallUi {
    /// `None` while the list is read.
    pub programs: Option<Arc<Vec<ProgramEntry>>>,
    pub selected: Option<usize>,
    /// The program the right-hand panel is about. Kept after an uninstall removes its entry
    /// from the list, so its leftovers can still be reviewed and removed.
    pub current: Option<InstalledApp>,
    /// Why the current program's uninstaller cannot run, from its list entry.
    pub current_missing: Option<String>,
    pub mode: Mode,
    /// Set while a job runs: the job writes its current phase here.
    pub status: Option<Arc<Mutex<String>>>,
    /// Set while the dialog waits for an uninstaller; Skip waiting raises it.
    pub skip: Option<Arc<AtomicBool>>,
    /// `None` until a scan has run for the selected program.
    pub leftovers: Option<Arc<Vec<Leftover>>>,
    pub ticked: Vec<bool>,
    /// Outcome of the last action: (succeeded, text).
    pub note: Option<(bool, String)>,
    pub programs_scroll: VirtualListScrollHandle,
    pub leftovers_scroll: VirtualListScrollHandle,
    /// Redraws the dialog while a job runs. Dropping it stops the redraws.
    ticker: Option<Task<()>>,
    /// The program search box, created on the first frame that has a window.
    pub search: Option<Entity<InputState>>,
    /// Current search text, lowercased by the matcher.
    pub query: String,
    _search_sub: Option<Subscription>,
}

impl UninstallUi {
    fn new() -> Self {
        Self {
            programs: None,
            selected: None,
            current: None,
            current_missing: None,
            mode: Mode::Clean,
            status: None,
            skip: None,
            leftovers: None,
            ticked: Vec::new(),
            note: None,
            programs_scroll: VirtualListScrollHandle::new(),
            leftovers_scroll: VirtualListScrollHandle::new(),
            ticker: None,
            search: None,
            query: String::new(),
            _search_sub: None,
        }
    }

    fn selected_app(&self) -> Option<&InstalledApp> {
        self.current.as_ref()
    }

    fn busy(&self) -> bool {
        self.status.is_some()
    }
}

/// Sets the phase text a background job shows.
fn set_status(status: &Mutex<String>, text: &str) {
    if let Ok(mut slot) = status.lock() {
        slot.clear();
        slot.push_str(text);
    }
}

/// Starts redrawing the dialog every quarter second, for as long as a job reports busy.
fn start_ticker(ui: &mut UninstallUi, cx: &mut Context<Shell>) {
    ui.ticker = Some(cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let keep = this
                .update(cx, |shell, cx| {
                    let busy = shell
                        .tools
                        .uninstall
                        .as_ref()
                        .is_some_and(UninstallUi::busy);
                    cx.notify();
                    busy
                })
                .unwrap_or_default();
            if !keep {
                break;
            }
        }
    }));
}

/// True when every word of `query` appears in the program's name, publisher or version.
/// An empty query matches everything.
pub(crate) fn matches_query(app: &InstalledApp, query: &str) -> bool {
    let haystack = fold(&format!("{} {} {}", app.name, app.publisher, app.version));
    query
        .split_whitespace()
        .all(|word| haystack.contains(&fold(word)))
}

/// Creates the program search box on the first frame that has a window. Its edits filter the
/// list as they happen.
pub(in crate::shell) fn ensure_search(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let Some(ui) = shell.tools.uninstall.as_mut() else {
        return;
    };
    if ui.search.is_some() {
        return;
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search programs"));
    let sub = cx.subscribe_in(
        &input,
        window,
        |shell: &mut Shell, input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(ui) = shell.tools.uninstall.as_mut()
            {
                ui.query = input.read(cx).value().to_string();
                cx.notify();
            }
        },
    );
    ui.search = Some(input);
    ui._search_sub = Some(sub);
}

impl Shell {
    /// Palette and File menu: "Uninstall programs…".
    pub(in crate::shell) fn open_uninstall(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.tools.uninstall = Some(UninstallUi::new());
        self.reload_installed(cx);
        cx.notify();
    }

    /// Refresh button: reads the program list again. Ignored while a job runs.
    pub(in crate::shell) fn refresh_uninstall_list(&mut self, cx: &mut Context<Self>) {
        if self.tools.uninstall.as_ref().is_none_or(UninstallUi::busy) {
            return;
        }
        self.reload_installed(cx);
        cx.notify();
    }

    /// Reads the program list again, with icons. The current program, its leftovers and the
    /// last outcome stay; the list highlight follows the program if it is still installed.
    fn reload_installed(&mut self, cx: &mut Context<Self>) {
        let job = cx.background_executor().spawn(async move {
            installed_apps()
                .into_iter()
                .take(MAX_PROGRAMS)
                .map(|app| {
                    let icon = app_icon_png(&app)
                        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
                    let missing = app.missing_uninstaller();
                    ProgramEntry { app, icon, missing }
                })
                .collect::<Vec<_>>()
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let programs = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.uninstall.as_mut() {
                    // A program that was just uninstalled is no longer in the list. It stays
                    // the current program, so its leftovers can still be removed.
                    let previous = ui.selected_app().map(|app| app.source.clone());
                    let list = Arc::new(programs);
                    ui.selected = previous.and_then(|source| {
                        list.iter().position(|entry| entry.app.source == source)
                    });
                    ui.programs = Some(list);
                }
                cx.notify();
            });
        }));
    }

    pub(in crate::shell) fn select_uninstall_app(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(ui) = self.tools.uninstall.as_mut()
            && !ui.busy()
        {
            ui.selected = Some(index);
            let entry = ui.programs.as_ref().and_then(|list| list.get(index));
            ui.current = entry.map(|entry| entry.app.clone());
            ui.current_missing = entry.and_then(|entry| entry.missing.clone());
            // With no uninstaller to run, Force Removal is the only way to clear the entry.
            if ui.current_missing.is_some() {
                ui.mode = Mode::Force;
            }
            ui.leftovers = None;
            ui.ticked.clear();
            ui.note = None;
        }
        cx.notify();
    }

    pub(in crate::shell) fn set_uninstall_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if let Some(ui) = self.tools.uninstall.as_mut()
            && !ui.busy()
        {
            ui.mode = mode;
            ui.note = None;
        }
        cx.notify();
    }

    pub(in crate::shell) fn tick_uninstall_leftover(
        &mut self,
        index: usize,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(slot) = self
            .tools
            .uninstall
            .as_mut()
            .and_then(|ui| ui.ticked.get_mut(index))
        {
            *slot = on;
            cx.notify();
        }
    }

    /// Clean removal runs the vendor uninstaller and waits for it to finish. Force Removal skips
    /// it. Either way the leftover scan runs only after that.
    pub(in crate::shell) fn start_uninstall_scan(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.tools.uninstall.as_mut() else {
            return;
        };
        if ui.busy() {
            return;
        }
        let Some(app) = ui.selected_app().cloned() else {
            return;
        };
        let force = ui.mode == Mode::Force || ui.current_missing.is_some();
        let status = Arc::new(Mutex::new(String::from("Starting…")));
        let skip = Arc::new(AtomicBool::new(false));
        ui.status = Some(status.clone());
        ui.skip = (!force).then(|| skip.clone());
        ui.leftovers = None;
        ui.ticked.clear();
        ui.note = None;
        start_ticker(ui, cx);

        let job = cx.background_executor().spawn(async move {
            let note = if force {
                None
            } else {
                let progress = |text: &str| set_status(&status, text);
                let result = run_uninstaller(&app, false, &progress, &skip);
                if skip.load(Ordering::Relaxed) {
                    set_status(&status, "Stopped waiting. Scanning for leftovers…");
                }
                Some(match result {
                    Ok(0) => (true, "The uninstaller finished.".to_string()),
                    Ok(code) => (
                        false,
                        format!("The uninstaller exited with code {code}. The scan still ran."),
                    ),
                    Err(error) => (false, format!("The uninstaller could not run: {error}")),
                })
            };
            set_status(&status, "Scanning for leftovers…");
            let leftovers = scan_leftovers(&app, &Roots::from_env());
            (note, leftovers)
        });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let (note, leftovers) = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.uninstall.as_mut() {
                    ui.status = None;
                    ui.skip = None;
                    ui.ticker = None;
                    ui.ticked = leftovers
                        .iter()
                        .map(|item| item.confidence.selected_by_default())
                        .collect();
                    ui.leftovers = Some(Arc::new(leftovers));
                    ui.note = note;
                }
                // The uninstaller may have removed the program's entry, so read the list again.
                shell.reload_installed(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Store apps have no uninstaller to scan for; the package is removed directly.
    pub(in crate::shell) fn start_store_removal(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.tools.uninstall.as_mut() else {
            return;
        };
        if ui.busy() {
            return;
        }
        let Some(app) = ui.selected_app() else {
            return;
        };
        let Source::StoreApp { package_full_name } = &app.source else {
            return;
        };
        let package = package_full_name.clone();
        ui.status = Some(Arc::new(Mutex::new("Removing the Store app…".to_string())));
        start_ticker(ui, cx);
        let job = cx
            .background_executor()
            .spawn(async move { remove_store_app(&package) });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.uninstall.as_mut() {
                    ui.status = None;
                    ui.ticker = None;
                    // A removed package has nothing left to review, so the panel goes back to
                    // "Choose a program".
                    if result.is_ok() {
                        ui.current = None;
                        ui.selected = None;
                    }
                    ui.note = Some(match result {
                        Ok(()) => (true, "The Store app was removed.".to_string()),
                        Err(error) => (
                            false,
                            format!("The Store app could not be removed: {error}"),
                        ),
                    });
                }
                shell.reload_installed(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Deletes the ticked leftovers. The reviewed list is the confirmation.
    pub(in crate::shell) fn remove_ticked_leftovers(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.tools.uninstall.as_mut() else {
            return;
        };
        if ui.busy() {
            return;
        }
        let Some(items) = ui.leftovers.clone() else {
            return;
        };
        let chosen: Vec<Leftover> = items
            .iter()
            .zip(&ui.ticked)
            .filter(|(_, on)| **on)
            .map(|(item, _)| item.clone())
            .collect();
        if chosen.is_empty() {
            return;
        }
        let chosen_sizes: Vec<(String, u64)> = chosen
            .iter()
            .map(|item| (item.display_path(), item.size_bytes))
            .collect();
        let needs_admin = chosen.iter().any(|item| {
            matches!(
                &item.target,
                timberstat_uninstall::Target::Registry {
                    hive: timberstat_uninstall::Hive::LocalMachine,
                    ..
                }
            )
        });
        let status = Arc::new(Mutex::new(if needs_admin {
            "Removing items. Keys under HKLM need administrator permission…".to_string()
        } else {
            "Removing items…".to_string()
        }));
        ui.status = Some(status);
        start_ticker(ui, cx);
        let job = cx
            .background_executor()
            .spawn(async move { delete_leftovers(&chosen, &Roots::from_env(), &backup_dir()) });
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let report = job.await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.uninstall.as_mut() {
                    ui.status = None;
                    ui.ticker = None;
                    let freed: u64 = chosen_sizes
                        .iter()
                        .filter(|(path, _)| report.removed.contains(path))
                        .map(|(_, bytes)| bytes)
                        .sum();
                    let mut text = report.summary();
                    if freed > 0 {
                        text.push_str(&format!(" {} freed.", format_bytes(freed)));
                    }
                    for (path, reason) in report.failed.iter().take(5) {
                        text.push_str(&format!("\n{path}: {reason}"));
                    }
                    ui.note = Some((report.is_complete(), text));
                    // Drop the removed items from the leftover list; failures stay, still ticked.
                    if let Some(items) = ui.leftovers.clone() {
                        let (kept, ticks): (Vec<Leftover>, Vec<bool>) = items
                            .iter()
                            .zip(&ui.ticked)
                            .filter(|(item, _)| !report.removed.contains(&item.display_path()))
                            .map(|(item, on)| (item.clone(), *on))
                            .unzip();
                        ui.leftovers = Some(Arc::new(kept));
                        ui.ticked = ticks;
                    }
                }
                // Removing the entry changes the program list, so read it again.
                shell.reload_installed(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// The dialog: a program list on the left; on the right, the chosen program's header, its
/// removal options, and its leftovers.
pub(in crate::shell) fn dialog(ui: &UninstallUi, p: Palette, handle: Entity<Shell>) -> Div {
    let title = "Uninstall programs";
    let Some(programs) = ui.programs.clone() else {
        let body = div()
            .v_flex()
            .gap_3()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new())
                    .child(div().text_sm().child("Listing installed programs…")),
            )
            .child(buttons(vec![close_button(handle)]));
        return dialog_frame_sized(
            title,
            Tag::secondary().child("Reading"),
            body,
            p,
            DIALOG_WIDTH,
        );
    };

    let left = program_list(ui, programs.clone(), p, handle.clone());
    let right = match ui.selected_app() {
        Some(app) => {
            let icon = ui
                .selected
                .and_then(|index| programs.get(index))
                .and_then(|entry| entry.icon.clone());
            detail_panel(ui, app, icon, p, handle.clone())
        }
        None => div()
            .v_flex()
            .gap_2()
            .child(section_heading("Choose a program", p))
            .child(div().text_sm().text_color(p.muted_foreground).child(
                "Pick a program on the left to see how it can be removed and what it left behind.",
            )),
    };

    // The content scrolls when a long leftover list and outcome would push the buttons off
    // screen; the buttons stay outside it.
    let content = div()
        .id("uninstall-content")
        .max_h(px(CONTENT_MAX_HEIGHT))
        .overflow_y_scrollbar()
        .child(
            div()
                .v_flex()
                .gap_3()
                .pr_2()
                .child(
                    div()
                        .h_flex()
                        .gap_4()
                        .items_start()
                        .child(left)
                        .child(div().flex_1().min_w_0().child(right)),
                )
                .child(outcome_banner(ui, p)),
        );
    let body = div()
        .v_flex()
        .gap_3()
        .child(content)
        .child(buttons(vec![close_button(handle)]));
    dialog_frame_sized(
        title,
        Tag::secondary().child(format!("{} programs", programs.len())),
        body,
        p,
        DIALOG_WIDTH,
    )
}

/// A virtual list with a vertical scroll bar drawn over its right edge.
fn with_scrollbar(list: impl IntoElement, scroll: &VirtualListScrollHandle) -> Div {
    div().relative().size_full().child(list).child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .child(Scrollbar::new(scroll)),
    )
}

fn section_heading(text: &str, p: Palette) -> Div {
    div()
        .h_flex()
        .gap_2()
        .items_center()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.muted_foreground)
                .child(text.to_uppercase()),
        )
        .child(div().flex_1().h(px(1.)).bg(p.border))
}

/// The program list: a search box, then a virtual list of the programs that match it.
fn program_list(
    ui: &UninstallUi,
    programs: Arc<Vec<ProgramEntry>>,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let visible: Vec<usize> = (0..programs.len())
        .filter(|&index| matches_query(&programs[index].app, &ui.query))
        .collect();
    let count = visible.len();
    let sizes = Rc::new(vec![size(px(300.), px(PROGRAM_ROW_HEIGHT)); count]);
    let selected = ui.selected;
    let refresh = handle.clone();
    let rows_handle = handle.clone();
    let rows_programs = programs.clone();
    let list = v_virtual_list(
        handle.clone(),
        "uninstall-programs",
        sizes,
        move |_, range, _, _| {
            range
                .map(|row| {
                    let index = visible[row];
                    let entry = &rows_programs[index];
                    let pick = rows_handle.clone();
                    let detail = program_detail(&entry.app, entry.missing.is_some());
                    let icon = match &entry.icon {
                        Some(image) => img(image.clone())
                            .size(px(28.))
                            .flex_none()
                            .into_any_element(),
                        None => div()
                            .size(px(28.))
                            .flex_none()
                            .rounded(p.radius_sm)
                            .bg(p.surface)
                            .into_any_element(),
                    };
                    let mut row_el = div()
                        .id(("uninstall-program", index))
                        .h(px(PROGRAM_ROW_HEIGHT))
                        .px_2()
                        .h_flex()
                        .gap_2()
                        .items_center()
                        .rounded(p.radius_sm)
                        .cursor_pointer()
                        .hover(|style| style.bg(p.surface))
                        .on_click(move |_, _, cx| {
                            pick.update(cx, |shell, cx| shell.select_uninstall_app(index, cx))
                        })
                        .child(icon)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .v_flex()
                                .child(div().text_sm().truncate().child(entry.app.name.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .truncate()
                                        .child(detail),
                                ),
                        );
                    if selected == Some(index) {
                        row_el = row_el.bg(p.surface);
                    }
                    row_el.into_any_element()
                })
                .collect::<Vec<_>>()
        },
    )
    .track_scroll(&ui.programs_scroll);
    let list = with_scrollbar(list, &ui.programs_scroll);

    let search = match ui.search.as_ref() {
        Some(input) => Input::new(input).small().cleanable(true).into_any_element(),
        None => div().h(px(28.)).into_any_element(),
    };
    let body = if count == 0 {
        div()
            .size_full()
            .p_3()
            .text_sm()
            .text_color(p.muted_foreground)
            .child(format!(
                "No programs match \u{201c}{}\u{201d}.",
                ui.query.trim()
            ))
            .into_any_element()
    } else {
        div().size_full().child(list).into_any_element()
    };

    div()
        .v_flex()
        .gap_2()
        .w(px(330.))
        .flex_none()
        .child(
            div()
                .h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(section_heading("Installed programs", p)),
                )
                .child(
                    Button::new("uninstall-refresh")
                        .outline()
                        .small()
                        .label("Refresh")
                        .disabled(ui.busy())
                        .on_click(move |_, _, cx| {
                            refresh.update(cx, |shell, cx| shell.refresh_uninstall_list(cx))
                        }),
                ),
        )
        .child(search)
        .child(
            div()
                .h(px(PROGRAM_LIST_HEIGHT))
                .w_full()
                .rounded(p.radius)
                .border_1()
                .border_color(p.border)
                .child(body),
        )
}

fn program_detail(app: &InstalledApp, missing: bool) -> String {
    if app.is_store_app() {
        return "Microsoft Store app".to_string();
    }
    let mut parts = Vec::new();
    if !app.publisher.is_empty() {
        parts.push(app.publisher.clone());
    }
    if !app.version.is_empty() {
        parts.push(app.version.clone());
    }
    if let Some(kib) = app.estimated_size_kib {
        parts.push(format_bytes(kib.saturating_mul(1024)));
    }
    if missing {
        parts.push("Uninstaller missing".to_string());
    }
    parts.join("  ·  ")
}

/// The right-hand panel for the selected program.
fn detail_panel(
    ui: &UninstallUi,
    app: &InstalledApp,
    icon: Option<Arc<Image>>,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let mut panel = div().v_flex().gap_4();

    // Header: icon, name, facts.
    let big_icon = match icon {
        Some(image) => img(image).size(px(44.)).flex_none().into_any_element(),
        None => div()
            .size(px(44.))
            .flex_none()
            .rounded(p.radius)
            .bg(p.surface)
            .into_any_element(),
    };
    let location = match app.install_location.as_ref() {
        Some(path) => path.display().to_string(),
        None if app.is_store_app() => "Installed as a Store package".to_string(),
        None => "Install location unknown".to_string(),
    };
    panel = panel.child(
        div().h_flex().gap_3().items_center().child(big_icon).child(
            div()
                .flex_1()
                .min_w_0()
                .v_flex()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(app.name.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .child(program_detail(app, ui.current_missing.is_some())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .truncate()
                        .child(location),
                ),
        ),
    );

    if app.is_store_app() {
        panel = panel.child(section_heading("Remove", p)).child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Removes the package for the current user."),
        );
        let remove = handle.clone();
        let button = Button::new("uninstall-store")
            .primary()
            .label("Remove Store app")
            .disabled(ui.busy())
            .on_click(move |_, _, cx| remove.update(cx, |shell, cx| shell.start_store_removal(cx)));
        panel = panel.child(div().h_flex().justify_end().child(button));
        return panel;
    }

    // A stale entry: say why, and leave only Force Removal.
    let missing = ui.current_missing.clone();
    if let Some(reason) = &missing {
        panel = panel.child(
            div()
                .p_2()
                .rounded(p.radius)
                .border_1()
                .border_color(p.warning)
                .text_xs()
                .text_color(p.warning)
                .child(format!(
                    "{reason} Windows still lists the program, but there is nothing to run. \
                     Force removal clears its entry and any leftovers that remain."
                )),
        );
    }

    // Section 1: how to remove.
    let (explain, action_label) = match ui.mode {
        Mode::Clean => (
            "Runs the program's own uninstaller and waits for it to finish. Then it looks for leftovers. Nothing is deleted until you review them.",
            "Uninstall and scan",
        ),
        Mode::Force => (
            "Skips the program's uninstaller and removes its entries and leftovers directly. Use it only when the uninstaller is broken or missing: the program's own cleanup will not run.",
            "Force remove and scan",
        ),
    };
    let clean_handle = handle.clone();
    let force_handle = handle.clone();
    let modes = div()
        .h_flex()
        .gap_2()
        .child(mode_button(
            "uninstall-mode-clean",
            "Clean removal",
            ui.mode == Mode::Clean,
            ui.busy() || missing.is_some(),
            move |cx| {
                clean_handle.update(cx, |shell, cx| shell.set_uninstall_mode(Mode::Clean, cx))
            },
        ))
        .child(mode_button(
            "uninstall-mode-force",
            "Force removal",
            ui.mode == Mode::Force,
            ui.busy(),
            move |cx| {
                force_handle.update(cx, |shell, cx| shell.set_uninstall_mode(Mode::Force, cx))
            },
        ));
    let run = handle.clone();
    let action = Button::new("uninstall-run")
        .primary()
        .label(action_label)
        .disabled(ui.busy())
        .on_click(move |_, _, cx| run.update(cx, |shell, cx| shell.start_uninstall_scan(cx)));
    panel = panel
        .child(section_heading("1 · Remove", p))
        .child(modes)
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(explain),
        )
        .child(div().h_flex().justify_end().child(action));

    // Progress or outcome.
    panel = panel.child(progress_line(ui, p, handle.clone()));

    // Section 2: leftovers.
    if let Some(leftovers) = ui.leftovers.clone() {
        panel = panel.child(leftover_section(ui, leftovers, p, handle));
    }
    panel
}

/// Spinner and phase text while a job runs, with Skip waiting while an uninstaller is watched.
fn progress_line(ui: &UninstallUi, p: Palette, handle: Entity<Shell>) -> Div {
    let Some(status) = &ui.status else {
        return div();
    };
    let text = status.lock().map(|s| s.clone()).unwrap_or_default();
    let mut line = div()
        .h_flex()
        .gap_2()
        .items_center()
        .child(Spinner::new())
        .child(div().flex_1().min_w_0().text_sm().child(text));
    if let Some(skip) = &ui.skip {
        let skip = skip.clone();
        let already = skip.load(Ordering::Relaxed);
        line = line.child(
            Button::new("uninstall-skip-wait")
                .outline()
                .small()
                .label("Skip waiting")
                .disabled(already)
                .on_click(move |_, _, cx| {
                    skip.store(true, Ordering::Relaxed);
                    handle.update(cx, |_, cx| cx.notify());
                }),
        );
    }
    let _ = p;
    line
}

/// The outcome of the last action, shown under the whole dialog so it survives selection changes.
fn outcome_banner(ui: &UninstallUi, p: Palette) -> Div {
    match &ui.note {
        Some((ok, text)) => {
            let color = if *ok { p.foreground } else { p.warning };
            div()
                .v_flex()
                .p_2()
                .rounded(p.radius)
                .bg(p.surface)
                .border_1()
                .border_color(if *ok { p.border } else { p.warning })
                .child(div().text_sm().text_color(color).child(text.clone()))
        }
        None => div(),
    }
}

/// Section 2: the leftovers, with column headings and a virtual list.
fn leftover_section(
    ui: &UninstallUi,
    leftovers: Arc<Vec<Leftover>>,
    p: Palette,
    handle: Entity<Shell>,
) -> Div {
    let mut section = div()
        .v_flex()
        .gap_2()
        .child(section_heading("2 · Leftovers", p));
    if leftovers.is_empty() {
        return section.child(
            div()
                .text_sm()
                .text_color(p.muted_foreground)
                .child("No leftovers found."),
        );
    }

    // Column headings.
    section = section.child(
        div()
            .h_flex()
            .gap_2()
            .px_2()
            .text_xs()
            .text_color(p.muted_foreground)
            .child(div().w(px(20.)))
            .child(div().flex_1().child("Item"))
            .child(div().w(px(70.)).child("Confidence"))
            .child(div().w(px(70.)).text_right().child("Size")),
    );

    let count = leftovers.len();
    let sizes = Rc::new(vec![size(px(PANEL_WIDTH), px(LEFTOVER_ROW_HEIGHT)); count]);
    let ticked = ui.ticked.clone();
    let rows_handle = handle.clone();
    let rows = leftovers.clone();
    let list = v_virtual_list(
        handle.clone(),
        "uninstall-leftovers",
        sizes,
        move |_, range, _, _| {
            range
                .map(|index| {
                    let item = &rows[index];
                    let tick = rows_handle.clone();
                    let (tag, tag_color) = match item.confidence {
                        Confidence::Certain => ("Certain", p.foreground),
                        Confidence::Likely => ("Likely", p.muted_foreground),
                        Confidence::Review => ("Review", p.warning),
                    };
                    let size_text = if item.size_bytes > 0 {
                        format_bytes(item.size_bytes)
                    } else {
                        String::new()
                    };
                    div()
                        .h(px(LEFTOVER_ROW_HEIGHT))
                        .px_2()
                        .h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Checkbox::new(("uninstall-leftover", index))
                                .checked(ticked.get(index).copied().unwrap_or(false))
                                .accessibility_label(item.label.clone())
                                .on_click(move |on, _, cx| {
                                    let on = *on;
                                    tick.update(cx, |shell, cx| {
                                        shell.tick_uninstall_leftover(index, on, cx)
                                    })
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .truncate()
                                .child(item.display_path()),
                        )
                        .child(div().w(px(70.)).text_xs().text_color(tag_color).child(tag))
                        .child(
                            div()
                                .w(px(70.))
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .text_right()
                                .child(size_text),
                        )
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        },
    )
    .track_scroll(&ui.leftovers_scroll);
    let list = with_scrollbar(list, &ui.leftovers_scroll);

    section = section.child(
        div()
            .h(px(LEFTOVER_LIST_HEIGHT))
            .w_full()
            .rounded(p.radius)
            .border_1()
            .border_color(p.border)
            .child(list),
    );

    let ticked_count = ui.ticked.iter().filter(|on| **on).count();
    let bytes: u64 = leftovers
        .iter()
        .zip(&ui.ticked)
        .filter(|(_, on)| **on)
        .map(|(item, _)| item.size_bytes)
        .sum();
    let remove = handle;
    let button = Button::new("uninstall-remove")
        .primary()
        .label(format!(
            "Remove {ticked_count} selected ({})",
            format_bytes(bytes)
        ))
        .disabled(ticked_count == 0 || ui.busy())
        .on_click(move |_, _, cx| remove.update(cx, |shell, cx| shell.remove_ticked_leftovers(cx)));
    section
        .child(
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child("Files go to the Recycle Bin. Registry keys are backed up as .reg files first. Items marked Review start unticked."),
        )
        .child(div().h_flex().justify_end().child(button))
}

fn mode_button(
    id: &'static str,
    label: &'static str,
    active: bool,
    disabled: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> Button {
    let button = Button::new(id)
        .label(label)
        .disabled(disabled)
        .on_click(move |_, _, cx| on_click(cx));
    if active {
        button.primary()
    } else {
        button.outline()
    }
}

fn close_button(handle: Entity<Shell>) -> Button {
    Button::new("uninstall-close")
        .outline()
        .label("Close")
        .on_click(move |_, _, cx| handle.update(cx, |shell, cx| shell.close_tool(cx)))
}

fn buttons(children: Vec<Button>) -> Div {
    div().h_flex().justify_end().gap_2().children(children)
}
