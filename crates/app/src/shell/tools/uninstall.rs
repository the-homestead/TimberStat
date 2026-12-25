//! Installed programs: pick one, uninstall it (or Force Removal, which skips its uninstaller),
//! then review the leftovers the deep scan finds and remove the ticked ones. Store apps are
//! removed as packages.
//!
//! Work runs on background threads. Each job writes a short status line into a shared slot, and
//! a ticker redraws the dialog while the slot is set, so the spinner and the phase text stay
//! current. Files go to the Recycle Bin; registry keys are exported first, and keys that need
//! administrator rights are removed after one UAC prompt. See the `timberstat-uninstall` crate.
//! `uninstall_view` draws the window.

use std::cmp::Ordering as CmpOrdering;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::Subscription;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use timberstat_uninstall::{
    InstalledApp, Leftover, Roots, Source, app_icon_png, backup_dir, delete_leftovers, fold,
    installed_apps, remove_store_app, run_uninstaller, scan_leftovers,
};

use super::Shell;
use crate::scan::format_bytes;

/// Programs shown in the list before the dialog asks for a narrower search. The list itself is
/// virtualised, so this only bounds the data held in memory.
const MAX_PROGRAMS: usize = 2000;

/// Rows that Page Up and Page Down move.
const PAGE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Mode {
    /// Run the program's uninstaller, wait for it, then scan for leftovers.
    Clean,
    /// Skip the uninstaller and remove the program's entries and leftovers directly.
    Force,
}

/// The columns the program list can be sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Column {
    Name,
    Size,
    Installed,
}

/// Which programs the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Filter {
    All,
    Desktop,
    Store,
    /// Programs Windows still lists although their uninstaller is gone.
    Broken,
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::All, Self::Desktop, Self::Store, Self::Broken];

    pub fn shows(self, entry: &ProgramEntry) -> bool {
        match self {
            Self::All => true,
            Self::Desktop => !entry.app.is_store_app(),
            Self::Store => entry.app.is_store_app(),
            Self::Broken => entry.missing.is_some(),
        }
    }
}

/// One program in the list, with its icon when the shell has one.
pub(in crate::shell) struct ProgramEntry {
    pub app: InstalledApp,
    /// The name shown, and its folded form for sorting.
    pub title: String,
    sort_name: String,
    /// `None` when the program reports no size, or zero.
    pub bytes: Option<u64>,
    /// `2026-01-31`, when the date is known.
    pub installed: Option<String>,
    pub icon: Option<Arc<Image>>,
    /// Why its uninstaller cannot run, checked once when the list is read (a disconnected drive
    /// can be slow to answer, so the check never runs while drawing).
    pub missing: Option<String>,
}

impl ProgramEntry {
    fn new(app: InstalledApp) -> Self {
        let title = app.title();
        Self {
            icon: app_icon_png(&app)
                .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes))),
            missing: app.missing_uninstaller(),
            sort_name: fold(&title),
            title,
            bytes: app
                .estimated_size_kib
                .filter(|kib| *kib > 0)
                .map(|kib| kib.saturating_mul(1024)),
            installed: app.installed_on(),
            app,
        }
    }
}

/// How a list row compares under one column. Unknown sizes and dates go last either way.
fn compare(a: &ProgramEntry, b: &ProgramEntry, column: Column, descending: bool) -> CmpOrdering {
    fn known<T: Ord>(a: Option<T>, b: Option<T>, descending: bool) -> CmpOrdering {
        match (a, b) {
            (Some(a), Some(b)) if descending => b.cmp(&a),
            (Some(a), Some(b)) => a.cmp(&b),
            (a, b) => b.is_some().cmp(&a.is_some()),
        }
    }
    let by_name = a.sort_name.cmp(&b.sort_name);
    match column {
        Column::Name if descending => by_name.reverse(),
        Column::Name => by_name,
        Column::Size => known(a.bytes, b.bytes, descending).then(by_name),
        Column::Installed => {
            known(a.installed.as_ref(), b.installed.as_ref(), descending).then(by_name)
        }
    }
}

/// What the side panel shows for the current program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Stage {
    /// Nothing chosen yet.
    Pick,
    /// Chosen, nothing run.
    Ready,
    Working,
    /// The scan has run: its leftovers, or word that there are none.
    Review,
}

/// Whether Windows still lists the program after a removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum Listed {
    /// The list is being read again.
    Checking,
    Gone,
    Still,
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
    /// Its icon, kept like `current`.
    pub current_icon: Option<Arc<Image>>,
    pub mode: Mode,
    pub filter: Filter,
    pub column: Column,
    pub descending: bool,
    /// Set while the program list is read again.
    pub refreshing: bool,
    /// The window size at the last frame. The dialog fits inside it.
    pub room: Size<Pixels>,
    /// Set while a job runs: the job writes its current phase here.
    pub status: Option<Arc<Mutex<String>>>,
    /// Set while the dialog waits for an uninstaller; Skip waiting raises it.
    pub skip: Option<Arc<AtomicBool>>,
    /// `None` until a scan has run for the selected program.
    pub leftovers: Option<Arc<Vec<Leftover>>>,
    pub ticked: Vec<bool>,
    /// Outcome of the last action: (succeeded, text).
    pub note: Option<(bool, String)>,
    pub programs_scroll: UniformListScrollHandle,
    pub leftovers_scroll: UniformListScrollHandle,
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
            current_icon: None,
            mode: Mode::Clean,
            filter: Filter::All,
            column: Column::Size,
            descending: true,
            refreshing: false,
            room: size(px(1280.), px(800.)),
            status: None,
            skip: None,
            leftovers: None,
            ticked: Vec::new(),
            note: None,
            programs_scroll: UniformListScrollHandle::new(),
            leftovers_scroll: UniformListScrollHandle::new(),
            ticker: None,
            search: None,
            query: String::new(),
            _search_sub: None,
        }
    }

    /// The rows to list, as indexes into `programs`: filtered, searched and sorted.
    pub(super) fn rows(&self) -> Vec<usize> {
        let Some(programs) = self.programs.as_deref() else {
            return Vec::new();
        };
        let mut rows: Vec<usize> = (0..programs.len())
            .filter(|&at| self.filter.shows(&programs[at]))
            .filter(|&at| matches_query(&programs[at].app, &self.query))
            .collect();
        rows.sort_by(|&a, &b| compare(&programs[a], &programs[b], self.column, self.descending));
        rows
    }

    pub(super) fn stage(&self) -> Stage {
        if self.busy() {
            Stage::Working
        } else if self.current.is_none() {
            Stage::Pick
        } else if self.leftovers.is_some() {
            Stage::Review
        } else {
            Stage::Ready
        }
    }

    pub(super) fn listed(&self) -> Listed {
        match self.selected {
            _ if self.refreshing => Listed::Checking,
            Some(_) => Listed::Still,
            None => Listed::Gone,
        }
    }

    fn selected_app(&self) -> Option<&InstalledApp> {
        self.current.as_ref()
    }

    pub(super) fn busy(&self) -> bool {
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

/// True when every word of `query` appears in the program's names, publisher or version.
/// An empty query matches everything.
pub(crate) fn matches_query(app: &InstalledApp, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let haystack = fold(&format!(
        "{} {} {} {}",
        app.title(),
        app.name,
        app.publisher,
        app.version
    ));
    query
        .split_whitespace()
        .all(|word| haystack.contains(&fold(word)))
}

/// Notes the window size, and creates the program search box on the first frame that has a
/// window. The box takes the keyboard, and its edits filter the list as they happen.
pub(in crate::shell) fn ensure_search(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let Some(ui) = shell.tools.uninstall.as_mut() else {
        return;
    };
    ui.room = window.viewport_size();
    if ui.search.is_some() {
        return;
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search programs"));
    input.update(cx, |input, cx| input.focus(window, cx));
    let sub = cx.subscribe_in(
        &input,
        window,
        |shell: &mut Shell, input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(ui) = shell.tools.uninstall.as_mut()
            {
                ui.query = input.read(cx).value().to_string();
                ui.programs_scroll.scroll_to_item(0, ScrollStrategy::Top);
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
        if let Some(ui) = self.tools.uninstall.as_mut() {
            ui.refreshing = true;
        }
        let job = cx.background_executor().spawn(async move {
            installed_apps()
                .into_iter()
                .take(MAX_PROGRAMS)
                .map(ProgramEntry::new)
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
                    ui.refreshing = false;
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
            ui.current_icon = entry.and_then(|entry| entry.icon.clone());
            // With no uninstaller to run, Force Removal is the only way to clear the entry.
            // Any other program starts from the normal way, whatever the last one used.
            ui.mode = if ui.current_missing.is_some() {
                Mode::Force
            } else {
                Mode::Clean
            };
            ui.leftovers = None;
            ui.ticked.clear();
            ui.note = None;
        }
        cx.notify();
    }

    /// Sorts by `column`. The same column again turns the order around.
    pub(in crate::shell) fn sort_uninstall(&mut self, column: Column, cx: &mut Context<Self>) {
        if let Some(ui) = self.tools.uninstall.as_mut() {
            ui.descending = if ui.column == column {
                !ui.descending
            } else {
                column != Column::Name
            };
            ui.column = column;
            ui.programs_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    pub(in crate::shell) fn filter_uninstall(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if let Some(ui) = self.tools.uninstall.as_mut() {
            ui.filter = filter;
            ui.programs_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// Moves the chosen program with the keyboard. Returns true when the key was used.
    pub(in crate::shell) fn uninstall_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(ui) = self.tools.uninstall.as_ref() else {
            return false;
        };
        let rows = ui.rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return false;
        };
        let at = ui
            .selected
            .and_then(|selected| rows.iter().position(|&row| row == selected));
        let next = match (key, at) {
            ("home", _) | ("down" | "pagedown", None) => 0,
            ("end", _) | ("up" | "pageup", None) => last,
            ("down", Some(at)) => at + 1,
            ("up", Some(at)) => at.saturating_sub(1),
            ("pagedown", Some(at)) => at + PAGE,
            ("pageup", Some(at)) => at.saturating_sub(PAGE),
            _ => return false,
        }
        .min(last);
        ui.programs_scroll
            .scroll_to_item(next, ScrollStrategy::Center);
        if at != Some(next) {
            self.select_uninstall_app(rows[next], cx);
        }
        true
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

#[cfg(test)]
#[path = "uninstall_tests.rs"]
mod tests;
