//! The update notice. When a newer stable release exists, the status bar shows an entry; a
//! click opens a confirmation dialog. Confirming downloads, checks and installs the release,
//! then restarts the app. Nothing else is asked of the user. A portable copy, or one installed
//! for all users, cannot be replaced that way; its dialog opens the download page instead.

use gpui_kit::component::dialog::{DialogAction, DialogClose, DialogFooter};
use gpui_kit::component::{WindowExt, button::Button, button::ButtonVariants};
use gpui_kit::*;
use semver::Version;

use super::Shell;
use super::widgets::Palette;
use crate::updater::{self, Update};

/// How the update is progressing and what, if anything, failed.
#[derive(Default)]
pub struct UpdateUi {
    /// The check runs once per launch.
    started: bool,
    /// A newer release, once the check has found one.
    pub offered: Option<Update>,
    /// Text for the footer while the update runs.
    stage: Option<&'static str>,
    /// The last update attempt's error, shown in the footer until the next attempt.
    error: Option<String>,
    task: Option<Task<()>>,
}

#[cfg(test)]
impl UpdateUi {
    /// Marks the release check as done, so a test window never reaches the network.
    pub(super) fn skip_check(&mut self) {
        self.started = true;
    }
}

impl Shell {
    /// Starts the release check the first time it is called. Only Windows builds check, since
    /// only Windows installs are supported.
    pub(super) fn ensure_update_check(&mut self, cx: &mut Context<Self>) {
        if self.update.started {
            return;
        }
        self.update.started = true;
        if !cfg!(windows) {
            return;
        }
        let Ok(current) = Version::parse(env!("CARGO_PKG_VERSION")) else {
            return;
        };
        let job = cx
            .background_executor()
            .spawn(async move { updater::check_latest(&current) });
        self.update.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |shell, cx| {
                match outcome {
                    Ok(update) => shell.update.offered = update,
                    Err(error) => tracing::warn!(%error, "update check failed"),
                }
                cx.notify();
            });
        }));
    }

    /// Opens the confirmation dialog for the offered update.
    pub(super) fn open_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(update) = self.update.offered.clone() else {
            return;
        };
        let handle = cx.entity();
        let installs = updater::can_self_update();
        window.open_dialog(cx, move |dialog, _, cx| {
            let p = Palette::from_app(cx);
            let current = env!("CARGO_PKG_VERSION");
            let body = div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().child(format!(
                    "TimberStat {} is available. You have {current}.",
                    update.version
                )))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted_foreground)
                        .child(if installs {
                            "TimberStat will download the new version, check it, install it \
                             and restart. You don't need to do anything else."
                        } else {
                            "This copy is portable or installed for all users, so it can't \
                             update itself. Download the new version and replace this one."
                        }),
                );
            let confirm = handle.clone();
            dialog
                .title("Update available")
                .w(px(440.))
                .child(body)
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(|button| button.label("Later")))
                        .child(
                            DialogAction::new().child(
                                Button::new("update-now")
                                    .primary()
                                    .label(if installs {
                                        "Update now"
                                    } else {
                                        "Open download page"
                                    })
                                    .on_click(move |_, _, cx| {
                                        if installs {
                                            confirm.update(cx, |shell, cx| shell.start_update(cx));
                                        } else {
                                            cx.open_url(updater::RELEASES_PAGE);
                                        }
                                    }),
                            ),
                        ),
                )
        });
    }

    /// Downloads, checks and installs the offered release on a worker, then quits so the
    /// installer can replace the running program. Ignored while an update is already running.
    pub(super) fn start_update(&mut self, cx: &mut Context<Self>) {
        let Some(update) = self.update.offered.clone() else {
            return;
        };
        if self.update.stage.is_some() {
            return;
        }
        self.update.stage = Some("Downloading update…");
        self.update.error = None;
        cx.notify();

        let job = cx.background_executor().spawn(async move {
            let setup = updater::fetch_verified(&update)?;
            let exe = std::env::current_exe().map_err(|error| error.to_string())?;
            updater::install_and_restart(&setup, &exe)
        });
        self.update.task = Some(cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |shell, cx| match outcome {
                Ok(()) => {
                    shell.update.stage = Some("Installing update…");
                    cx.notify();
                    cx.quit();
                }
                Err(error) => {
                    tracing::warn!(%error, "update failed");
                    shell.update.stage = None;
                    shell.update.error = Some(error);
                    cx.notify();
                }
            });
        }));
    }
}

/// The footer entry: the update's state while there is one, or nothing.
pub(super) fn footer_entry(shell: &Shell, handle: Entity<Shell>) -> Option<Button> {
    let label = if let Some(stage) = shell.update.stage {
        stage.to_string()
    } else if shell.update.error.is_some() {
        "Update failed. Click to try again".to_string()
    } else {
        let version = shell.update.offered.as_ref()?.version.to_string();
        format!("Update available: {version}")
    };
    Some(
        Button::new("update-entry")
            .ghost()
            .label(label)
            .on_click(move |_, window, cx| {
                handle.update(cx, |shell, cx| shell.open_update_dialog(window, cx));
            }),
    )
}
