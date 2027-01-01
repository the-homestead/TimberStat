//! Main window layout: the top bar (toolbar.rs), the folder tree as the main area, and
//! the graphs in a tabbed pane below it. Before a tree exists, the scan's progress or result
//! fills the main area.

use gpui_kit::component::{
    button::Button, label::Label, progress::Progress, spinner::Spinner, status_bar::StatusBar,
    tag::Tag, *,
};
use gpui_kit::*;
use timberstat_ntfs::SummaryProgress;

use super::{
    Phase, Shell, fileops_ui, menu::menu_overlay, menubar, palette, results::*, toolbar, tour,
    widgets, widgets::*, workspace, workspace_bar,
};
use crate::platform;

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_search(window, cx);
        self.ensure_archive_input(window, cx);
        fileops_ui::ensure_inputs(self, window, cx);
        super::tools::ensure_inputs(self, window, cx);
        super::workspace_manager::ensure_input(self, window, cx);
        palette::refresh(self);
        self.ensure_compare_loaded(cx);
        self.ensure_update_check(cx);
        // GPUI's rem is 16px. Scaling it scales every rem-based size: text and most spacing.
        window.set_rem_size(px(16.0 * self.ui_scale));
        let p = Palette::from_app(cx);
        super::menu::ensure_popup(self, window, cx);
        let handle = cx.entity();
        // The treemap's layout cache and hover live across frames under one stable key.
        let treemap_slot = window
            .use_keyed_state("treemap-slot", cx, |_, _| super::treemap::Slot::default())
            .read(cx)
            .clone();

        // Keep focus inside the shell so menu and palette actions reach its listeners. Inputs
        // and dialogs that take focus keep it; this only fills the gap when nothing has it.
        if window.focused(cx).is_none() {
            self.key_focus.focus(window, cx);
        }
        let root = div()
            .size_full()
            .key_context(super::keymap::ROOT_CONTEXT)
            .track_focus(&self.key_focus)
            .on_action(cx.listener(
                |shell: &mut Shell, _: &crate::OpenCommandPalette, window, cx| {
                    shell.open_command_palette(window, cx);
                },
            ));
        menubar::bind(root, cx)
            .v_flex()
            .bg(p.background)
            .text_color(p.foreground)
            .child(menubar::title_bar(self, cx))
            .child(toolbar::bar(self, p, handle.clone(), window))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .p_4()
                    .child(workspace::area(self, p, handle.clone(), treemap_slot, cx))
                    .children(tour::anchor(self, tour::Target::Widgets))
                    .children(fileops_ui::delete_card(self, p, handle.clone())),
            )
            .child(status_bar(self, p, handle.clone()))
            .children(menu_overlay(self, p, handle.clone()))
            .children(fileops_ui::overlays(self, p, handle.clone()))
            .children(super::tools::overlay(self, p, handle.clone()))
            .children(palette::overlay(self, p, handle))
            .children(self.node_hover.and_then(|(node, at)| {
                self.tree.as_ref().map(|files| {
                    widgets::floating_card(at, widgets::node_hover_card(files, node, self.basis, p))
                })
            }))
            .children(tour::overlay(self, p, window, cx))
    }
}

pub(super) fn summary_content(phase: &Phase, p: Palette, handle: Entity<Shell>) -> Div {
    match phase {
        Phase::Idle => message_block(
            "Choose a volume",
            if platform::FAST_NTFS_AVAILABLE {
                "Pick a drive in the toolbar. Walk mode works without administrator rights. Fast mode asks Windows for permission, then reads the file table."
            } else {
                "Pick a drive in the toolbar. Walk mode reads every folder and needs no special rights. Fast NTFS is not available on this system."
            },
            p,
        ),
        Phase::Checking { drive } => message_block(
            "Checking the disk",
            &format!(
                "Asking Windows whether {} is a spinning hard disk, to pick Fast or Walk.",
                drive.display()
            ),
            p,
        ),
        Phase::Walking {
            root,
            entries,
            pause,
            ..
        } => {
            let paused = pause.is_paused();
            let pause_handle = handle.clone();
            let pause_button = Button::new("pause-walk")
                .outline()
                .label(if paused { "Resume" } else { "Pause" })
                .on_click(move |_, _, cx| {
                    pause_handle.update(cx, |shell, cx| shell.toggle_pause(cx));
                });
            let cancel = Button::new("cancel-walk")
                .outline()
                .label("Cancel scan")
                .on_click(move |_, _, cx| {
                    handle.update(cx, |shell, cx| shell.cancel_walk(cx));
                });
            div()
                .v_flex()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .gap_2()
                        .items_center()
                        .child(Spinner::new())
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                            if paused {
                                format!("Paused: {}", root.display())
                            } else {
                                format!("Walking {}", root.display())
                            },
                        )),
                )
                .child(
                    Progress::new("walk-progress")
                        .loading(true)
                        .accessibility_label("Scanning folders"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child(entries_text(
                            entries.load(std::sync::atomic::Ordering::Relaxed),
                        )),
                )
                .child(div().h_flex().gap_2().child(pause_button).child(cancel))
        }
        Phase::Elevated {
            drive,
            granted,
            stage,
        } => elevated_view(drive, *granted, *stage, p),
        Phase::Walked(summary) => walked_result(summary, p),
        Phase::Reopened(summary, saved) => super::history_view::reopened_result(summary, saved, p),
        Phase::FastDone(summary) => fast_result(summary, p),
        Phase::Imported(summary) => super::scan_io::imported_view(summary, p),
        Phase::Busy { title, file } => super::scan_io::busy_view(title, file, p),
        Phase::Notice { title, message } => message_block(title, message, p),
        Phase::Cancelled(root) => message_block(
            "Scan cancelled",
            &format!(
                "{} was cancelled. No partial result is shown.",
                root.display()
            ),
            p,
        ),
        Phase::Failed { drive, message } => {
            message_block(&format!("Could not scan {drive}"), message, p)
        }
    }
}

/// `//./C:` from the helper becomes `C:\\` for display.
pub(super) fn drive_label(volume: &str) -> String {
    format!("{}\\", volume.trim_start_matches("//./"))
}

fn status_bar(shell: &Shell, p: Palette, handle: Entity<Shell>) -> StatusBar {
    let phase_text = match &shell.phase {
        Phase::Idle => "Ready".to_string(),
        Phase::Checking { drive } => format!("Checking disk type: {}", drive.display()),
        Phase::Walking { root, .. } => format!("Walking {}", root.display()),
        Phase::Elevated {
            drive,
            granted,
            stage,
        } => match stage {
            _ if !*granted => format!("Waiting for administrator approval: {}", drive.display()),
            Some(SummaryProgress::Reading { done, total }) => format!(
                "Reading {}: {} of {} MFT records",
                drive.display(),
                crate::scan::format_count(*done),
                crate::scan::format_count(*total)
            ),
            Some(SummaryProgress::Building) => {
                format!("Building the folder tree: {}", drive.display())
            }
            None => format!("Administrator access granted: {}", drive.display()),
        },
        Phase::Walked(summary) => format!("Walk finished: {}", summary.root.display()),
        Phase::Reopened(summary, _) => format!("Saved scan open: {}", summary.root.display()),
        Phase::FastDone(summary) => format!("Fast read finished: {}", drive_label(&summary.volume)),
        Phase::Imported(summary) => format!("Imported scan: {}", summary.root.display()),
        Phase::Busy { title, file } => format!("{title}: {file}"),
        Phase::Notice { title, .. } => title.clone(),
        Phase::Cancelled(_) => "Cancelled".to_string(),
        Phase::Failed { .. } => "Scan failed".to_string(),
    };
    let mut text = shell
        .history
        .notice
        .clone()
        .or_else(|| shell.last_scan_status())
        .unwrap_or(phase_text);
    if let Some(note) = &shell.export_note {
        text = format!("{text}  ·  {note}");
    }
    let mode = if shell.fast_mode {
        Tag::primary().child("Fast NTFS")
    } else {
        Tag::secondary().child("Walk")
    };
    let _ = p;
    let marked = shell.nav.marked.len();
    let text = if marked > 0 {
        format!("{text}  ·  {marked} marked (Ctrl+click to change)")
    } else {
        text
    };
    let update = super::update_ui::footer_entry(shell, handle.clone());
    let catch_up = super::last_scan::footer_entry(shell, handle.clone());
    let mut bar = StatusBar::new().left(Label::new(text)).right(
        div()
            .relative()
            .child(workspace_bar::switcher(shell, handle))
            .children(tour::anchor(shell, tour::Target::Workspaces)),
    );
    if let Some(entry) = catch_up {
        bar = bar.right(entry);
    }
    if let Some(entry) = update {
        bar = bar.right(entry);
    }
    bar.right(gpui_kit::component::separator::Separator::vertical())
        .right(mode)
}
