//! Saved-workspace state and Shell actions. The domain operations live in timberstat-core; this
//! module applies successful operations to the visible layout and persists them off the UI thread.

use std::path::PathBuf;

use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use timberstat_core::workspace::{
    WorkspaceLayout,
    saved::{
        WorkspaceDocument, WorkspacePreset, WorkspaceStoreError, default_workspaces_path,
        load_from, save_to,
    },
};

use super::Shell;

/// What the name field in the Workspaces dialog is open for.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Naming {
    New,
    Rename(String),
}

pub(super) struct WorkspaceUi {
    document: WorkspaceDocument,
    path: Option<PathBuf>,
    /// A rejected existing file makes this manager read-only for the run. In particular, a later
    /// layout drag cannot overwrite the rejected file through the automatic current-layout save.
    load_failed: bool,
    error: Option<String>,
    notice: Option<String>,
    name_input: Option<Entity<InputState>>,
    _name_sub: Option<Subscription>,
    naming: Option<Naming>,
    /// Holds the keyboard when the pressed button is gone, so Escape still reaches the dialog.
    body: Option<FocusHandle>,
}

impl WorkspaceUi {
    /// Restores the saved document, falling back to the layout from config.json only when no
    /// workspaces.json exists. No file is written by startup.
    pub(super) fn restore(fallback: WorkspaceLayout) -> (Self, WorkspaceLayout) {
        let mut state = Self {
            document: WorkspaceDocument::new(fallback.clone()),
            path: None,
            load_failed: false,
            error: None,
            notice: None,
            name_input: None,
            _name_sub: None,
            naming: None,
            body: None,
        };
        match default_workspaces_path() {
            Ok(path) => {
                state.path = Some(path.clone());
                // Tests run side by side over one folder. Each starts from its own layout, not
                // from what another one saved a moment ago.
                if cfg!(test) {
                    return (state, fallback);
                }
                match load_from(&path, fallback) {
                    Ok(document) => state.document = document,
                    Err(error) => {
                        tracing::error!(%error, "saved workspaces rejected; file left unchanged");
                        state.load_failed = true;
                        state.error = Some(format!(
                            "{error}. The file was left unchanged; workspace saving is disabled for this run."
                        ));
                    }
                }
            }
            Err(error) => {
                state.load_failed = true;
                state.error = Some(format!(
                    "No workspace configuration path is available: {error}. Workspace saving is disabled."
                ));
            }
        }
        let layout = state.document.layout.clone();
        (state, layout)
    }

    pub(super) fn document(&self) -> &WorkspaceDocument {
        &self.document
    }

    pub(super) fn name_input(&self) -> Option<&Entity<InputState>> {
        self.name_input.as_ref()
    }

    pub(super) fn naming(&self) -> Option<&Naming> {
        self.naming.as_ref()
    }

    pub(super) fn body(&self) -> Option<&FocusHandle> {
        self.body.as_ref()
    }

    pub(super) fn focus_body(&self, window: &mut Window, cx: &mut App) {
        if let Some(body) = &self.body {
            body.focus(window, cx);
        }
    }

    /// Forgets the last visit's open name field and messages. A read-only store keeps its error.
    pub(super) fn reset_dialog(&mut self) {
        self.naming = None;
        self.notice = None;
        if self.can_write() {
            self.error = None;
        }
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(super) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub(super) fn can_write(&self) -> bool {
        !self.load_failed && self.path.is_some()
    }

    fn input_value(&self, cx: &App) -> String {
        self.name_input
            .as_ref()
            .map(|input| input.read(cx).value().to_string())
            .unwrap_or_default()
    }

    fn current_changed(&mut self, layout: WorkspaceLayout) {
        self.document.layout = layout;
        self.notice = None;
    }

    fn edit_failed(&mut self, error: impl std::fmt::Display) {
        self.notice = None;
        self.error = Some(error.to_string());
    }
}

/// Creates the name field once. It is reused for saving and renaming, and Enter in it finishes
/// either one.
pub(super) fn ensure_input(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    if shell.workspaces.name_input.is_some() {
        return;
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Layout name"));
    let sub = cx.subscribe_in(
        &input,
        window,
        |shell: &mut Shell, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.finish_naming(window, cx);
            }
        },
    );
    shell.workspaces.name_input = Some(input);
    shell.workspaces._name_sub = Some(sub);
    shell.workspaces.body = Some(cx.focus_handle());
}

impl Shell {
    pub(super) fn switch_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        self.workspaces.error = None;
        match self.workspaces.document.switch(name) {
            Ok(()) => {
                self.layout = self.workspaces.document.layout.clone();
                // Old files asks about age, so its list starts with the oldest.
                self.largest.oldest_first = name == WorkspacePreset::OldFiles.name();
                self.persist_workspaces(cx, None);
            }
            Err(error) => self.workspaces.edit_failed(error),
        }
        cx.notify();
    }

    pub(super) fn restore_workspace(&mut self, cx: &mut Context<Self>) {
        self.workspaces.error = None;
        match self.workspaces.document.restore() {
            Ok(()) => {
                self.layout = self.workspaces.document.layout.clone();
                self.persist_workspaces(cx, Some("Restored the saved workspace layout.".into()));
            }
            Err(error) => self.workspaces.edit_failed(error),
        }
        cx.notify();
    }

    pub(super) fn save_workspace_as(&mut self, cx: &mut Context<Self>) {
        let name = self.workspaces.input_value(cx);
        self.workspaces.current_changed(self.layout.clone());
        self.workspaces.error = None;
        match self.workspaces.document.save_current_as(&name) {
            Ok(()) => {
                let notice = format!("Saved workspace '{}'.", self.workspaces.document.active);
                self.persist_workspaces(cx, Some(notice));
            }
            Err(error) => self.workspaces.edit_failed(error),
        }
        cx.notify();
    }

    pub(super) fn update_workspace(&mut self, cx: &mut Context<Self>) {
        self.workspaces.current_changed(self.layout.clone());
        self.workspaces.error = None;
        match self.workspaces.document.update_active() {
            Ok(()) => {
                let notice = format!("Updated workspace '{}'.", self.workspaces.document.active);
                self.persist_workspaces(cx, Some(notice));
            }
            Err(error) => self.workspaces.edit_failed(error),
        }
        cx.notify();
    }

    /// Opens the name field: empty for a new layout, or holding the name to change.
    pub(super) fn start_naming(
        &mut self,
        naming: Naming,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.workspaces.name_input.clone() else {
            return;
        };
        let name = match &naming {
            Naming::New => String::new(),
            Naming::Rename(name) => name.clone(),
        };
        self.workspaces.naming = Some(naming);
        self.workspaces.error = None;
        self.workspaces.notice = None;
        // A menu that is closing gives the keyboard back to its button first.
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                input.focus(window, cx);
            });
        });
        cx.notify();
    }

    /// Saves or renames with the name in the field. The field stays open when that fails.
    pub(super) fn finish_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.workspaces.naming.clone() {
            Some(Naming::New) => self.save_workspace_as(cx),
            Some(Naming::Rename(name)) => self.rename_workspace(&name, cx),
            None => return,
        }
        if self.workspaces.error.is_none() {
            self.stop_naming(window, cx);
        }
    }

    pub(super) fn stop_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspaces.naming = None;
        self.workspaces.focus_body(window, cx);
        cx.notify();
    }

    fn rename_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        let new_name = self.workspaces.input_value(cx);
        self.workspaces.error = None;
        match self.workspaces.document.rename(name, &new_name) {
            Ok(()) => {
                let notice = format!("Renamed '{name}' to '{}'.", new_name.trim());
                self.persist_workspaces(cx, Some(notice));
            }
            Err(error) => self.workspaces.edit_failed(error),
        }
        cx.notify();
    }

    pub(super) fn delete_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        self.workspaces.current_changed(self.layout.clone());
        self.workspaces.error = None;
        self.workspaces.naming = None;
        match self.workspaces.document.delete(name) {
            Ok(()) => {
                self.layout = self.workspaces.document.layout.clone();
                self.persist_workspaces(cx, Some(format!("Deleted '{name}'.")));
            }
            Err(error) => self.workspaces.edit_failed(error),
        }
        cx.notify();
    }

    /// Records the active layout, then writes one immutable document snapshot on a worker.
    /// Replacing a queued save keeps the newest action; the storage layer validates the destination
    /// again immediately before every atomic replacement.
    pub(super) fn save_layout(&mut self, cx: &mut Context<Self>) {
        self.layout_dirty = false;
        self.workspaces.current_changed(self.layout.clone());
        self.persist_workspaces(cx, None);
    }

    fn persist_workspaces(&mut self, cx: &mut Context<Self>, notice: Option<String>) {
        if !self.workspaces.can_write() {
            return;
        }
        let Some(path) = self.workspaces.path.clone() else {
            return;
        };
        let document = self.workspaces.document.clone();
        let job = cx
            .background_executor()
            .spawn(async move { save_to(&path, &document) });
        self.layout_save = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                match result {
                    Ok(()) => {
                        shell.workspaces.error = None;
                        if let Some(notice) = notice {
                            shell.workspaces.notice = Some(notice);
                        }
                    }
                    Err(error) => {
                        tracing::error!(%error, "saved workspaces not written");
                        if matches!(
                            &error,
                            WorkspaceStoreError::Parse { .. }
                                | WorkspaceStoreError::UnsupportedVersion { .. }
                                | WorkspaceStoreError::Invalid { .. }
                        ) {
                            shell.workspaces.load_failed = true;
                        }
                        shell
                            .workspaces
                            .edit_failed(format!("Workspace changes were not saved: {error}"));
                    }
                }
                cx.notify();
            });
        }));
    }
}
