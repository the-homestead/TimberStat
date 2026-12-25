//! Named visualization workspaces and the presets supported by the current widget layer.
//!
//! The document keeps the active layout separately from its saved snapshot. Moving a widget
//! therefore does not silently rewrite a custom workspace; Update does that explicitly, and
//! Restore reapplies the snapshot. The whole document is versioned and persisted by `storage`.

use serde::{Deserialize, Serialize};

use super::{Frame, Placement, WidgetKind, WorkspaceLayout};

pub const WORKSPACE_SCHEMA_VERSION: u32 = 1;
pub const WORKSPACES_FILE_NAME: &str = "workspaces.json";
const MAX_NAME_CHARS: usize = 64;

mod storage;
pub use storage::{WorkspaceStoreError, default_workspaces_path, load_from, save_to};

/// The built-in workspaces. Each one answers a single question about the scanned folder, given
/// in its description, and shows only the widgets that help answer it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspacePreset {
    DiskOverview,
    LargestFiles,
    FileTypes,
    OldFiles,
    Duplicates,
    Changes,
    FolderExplorer,
    DeveloperStorage,
}

pub const WORKSPACE_PRESETS: [WorkspacePreset; 8] = [
    WorkspacePreset::DiskOverview,
    WorkspacePreset::LargestFiles,
    WorkspacePreset::FileTypes,
    WorkspacePreset::OldFiles,
    WorkspacePreset::Duplicates,
    WorkspacePreset::Changes,
    WorkspacePreset::FolderExplorer,
    WorkspacePreset::DeveloperStorage,
];

/// Names that built-in workspaces had in older versions, and still have in saved files.
const OLD_NAMES: [(&str, WorkspacePreset); 4] = [
    ("Deep directory analysis", WorkspacePreset::FolderExplorer),
    ("Duplicate analysis", WorkspacePreset::Duplicates),
    ("File type analysis", WorkspacePreset::FileTypes),
    (
        "Developer storage analysis",
        WorkspacePreset::DeveloperStorage,
    ),
];

impl WorkspacePreset {
    pub fn name(self) -> &'static str {
        match self {
            Self::DiskOverview => "Disk overview",
            Self::LargestFiles => "Largest files",
            Self::FileTypes => "File types",
            Self::OldFiles => "Old files",
            Self::Duplicates => "Duplicates",
            Self::Changes => "Changes",
            Self::FolderExplorer => "Folder explorer",
            Self::DeveloperStorage => "Developer storage",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::DiskOverview => "Where did my space go?",
            Self::LargestFiles => "Which single files are the biggest?",
            Self::FileTypes => "What kinds of files fill the disk?",
            Self::OldFiles => "What big files have I not touched in years?",
            Self::Duplicates => "What do I have more than once?",
            Self::Changes => "What grew since the last scan I saved?",
            Self::FolderExplorer => "How is the space spread through nested folders?",
            Self::DeveloperStorage => "How much is build output, caches and packages?",
        }
    }

    pub fn layout(self) -> WorkspaceLayout {
        use WidgetKind as W;
        let widgets: &[(WidgetKind, [f32; 4])] = match self {
            Self::DiskOverview => return WorkspaceLayout::default(),
            // The list is the answer; the treemap shows where a file sits.
            Self::LargestFiles => &[
                (W::LargestFiles, [0.0, 0.0, 0.55, 1.0]),
                (W::Treemap, [0.55, 0.0, 0.45, 0.60]),
                (W::Extensions, [0.55, 0.60, 0.45, 0.40]),
            ],
            Self::FileTypes => &[
                (W::Extensions, [0.0, 0.0, 0.40, 1.0]),
                (W::Treemap, [0.40, 0.0, 0.60, 0.55]),
                (W::Composition, [0.40, 0.55, 0.60, 0.45]),
            ],
            Self::OldFiles => &[
                (W::LargestFiles, [0.0, 0.0, 0.50, 1.0]),
                (W::Heatmap, [0.50, 0.0, 0.50, 0.50]),
                (W::Timeline, [0.50, 0.50, 0.50, 0.50]),
            ],
            // Copies need room for their paths. The tree says what else is in the folder.
            Self::Duplicates => &[
                (W::Duplicates, [0.0, 0.0, 0.55, 1.0]),
                (W::Tree, [0.55, 0.0, 0.45, 1.0]),
            ],
            Self::Changes => &[
                (W::Compare, [0.0, 0.0, 0.55, 1.0]),
                (W::Tree, [0.55, 0.0, 0.45, 1.0]),
            ],
            Self::FolderExplorer => &[
                (W::Tree, [0.0, 0.0, 0.40, 1.0]),
                (W::Sunburst, [0.40, 0.0, 0.60, 0.60]),
                (W::Icicle, [0.40, 0.60, 0.60, 0.40]),
            ],
            // The treemap colors build output and caches, so the list and the picture agree.
            Self::DeveloperStorage => &[
                (W::DevStorage, [0.0, 0.0, 0.50, 1.0]),
                (W::Treemap, [0.50, 0.0, 0.50, 1.0]),
            ],
        };
        WorkspaceLayout {
            widgets: widgets
                .iter()
                .map(|&(kind, [x, y, w, h])| Placement {
                    kind,
                    frame: Frame::new(x, y, w, h),
                })
                .collect(),
        }
    }
}

/// A named snapshot that can be restored or updated with the active layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWorkspace {
    pub name: String,
    pub layout: WorkspaceLayout,
}

/// The on-disk workspace document. `layout` is the current layout, including unsaved changes;
/// `custom` holds explicit user snapshots. Unknown JSON fields are tolerated within a schema.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceDocument {
    pub schema_version: u32,
    pub active: String,
    pub layout: WorkspaceLayout,
    #[serde(default)]
    pub custom: Vec<SavedWorkspace>,
}

impl Default for WorkspaceDocument {
    fn default() -> Self {
        Self::new(WorkspacePreset::DiskOverview.layout())
    }
}

impl WorkspaceDocument {
    /// Starts from the layout migrated from the older config.json storage.
    pub fn new(layout: WorkspaceLayout) -> Self {
        Self {
            schema_version: WORKSPACE_SCHEMA_VERSION,
            active: WorkspacePreset::DiskOverview.name().to_string(),
            layout,
            custom: Vec::new(),
        }
    }

    pub fn is_active_custom(&self) -> bool {
        self.custom_index(&self.active).is_some()
    }

    pub fn is_modified(&self) -> bool {
        self.source_layout()
            .is_some_and(|source| source != self.layout)
    }

    pub fn source_layout(&self) -> Option<WorkspaceLayout> {
        WORKSPACE_PRESETS
            .into_iter()
            .find(|preset| preset.name() == self.active)
            .map(WorkspacePreset::layout)
            .or_else(|| {
                self.custom_index(&self.active)
                    .map(|index| self.custom[index].layout.clone())
            })
    }

    /// Switches to a preset or a custom snapshot and restores its saved layout.
    pub fn switch(&mut self, name: &str) -> Result<(), WorkspaceEditError> {
        let layout = self.layout_named(name).ok_or_else(|| {
            WorkspaceEditError::new(format!("Workspace '{name}' does not exist."))
        })?;
        self.active = name.to_string();
        self.layout = layout;
        Ok(())
    }

    /// Discards unsaved layout changes and restores the active saved snapshot.
    pub fn restore(&mut self) -> Result<(), WorkspaceEditError> {
        self.layout = self.source_layout().ok_or_else(|| {
            WorkspaceEditError::new("The active workspace has no saved snapshot to restore.")
        })?;
        Ok(())
    }

    /// Creates a custom workspace from the active layout and selects it.
    pub fn save_current_as(&mut self, name: &str) -> Result<(), WorkspaceEditError> {
        let name = clean_name(name)?;
        self.ensure_name_free(&name, None)?;
        self.custom.push(SavedWorkspace {
            name: name.clone(),
            layout: self.layout.clone(),
        });
        self.active = name;
        Ok(())
    }

    /// Replaces the active custom snapshot with the current layout. Presets stay immutable.
    pub fn update_active(&mut self) -> Result<(), WorkspaceEditError> {
        let index = self.editable_index(&self.active)?;
        self.custom[index].layout = self.layout.clone();
        Ok(())
    }

    /// Renames a custom workspace, the active one or another.
    pub fn rename(&mut self, name: &str, new_name: &str) -> Result<(), WorkspaceEditError> {
        let index = self.editable_index(name)?;
        let new_name = clean_name(new_name)?;
        self.ensure_name_free(&new_name, Some(index))?;
        if self.custom_index(&self.active) == Some(index) {
            self.active.clone_from(&new_name);
        }
        self.custom[index].name = new_name;
        Ok(())
    }

    /// Deletes a custom workspace. Deleting the active one goes back to Disk overview; deleting
    /// another leaves the layout on screen alone.
    pub fn delete(&mut self, name: &str) -> Result<(), WorkspaceEditError> {
        let index = self.editable_index(name)?;
        let was_active = self.custom_index(&self.active) == Some(index);
        self.custom.remove(index);
        if was_active {
            self.active = WorkspacePreset::DiskOverview.name().to_string();
            self.layout = WorkspacePreset::DiskOverview.layout();
        }
        Ok(())
    }

    /// Brings a file from an older version up to date: a built-in workspace that was renamed
    /// is found under its new name, and a custom one that now shares a name with a built-in one
    /// gets " (custom)" added. Layouts are never touched.
    pub(super) fn adopt_current_names(&mut self) {
        let is_builtin = |name: &str| {
            WORKSPACE_PRESETS
                .into_iter()
                .any(|preset| name_key(preset.name()) == name_key(name))
        };
        for index in 0..self.custom.len() {
            let old = self.custom[index].name.clone();
            // "Disk overview" was always built in, so a custom one was never valid.
            if !is_builtin(&old) || name_key(&old) == name_key(WORKSPACE_PRESETS[0].name()) {
                continue;
            }
            let free = (1..).find_map(|count| {
                let name = match count {
                    1 => format!("{old} (custom)"),
                    _ => format!("{old} (custom {count})"),
                };
                self.custom_index(&name).is_none().then_some(name)
            });
            let Some(new) = free else { continue };
            // The file is older than the built-in workspace, so its active name means this one.
            if name_key(&self.active) == name_key(&old) {
                self.active.clone_from(&new);
            }
            self.custom[index].name = new;
        }
        if self.custom_index(&self.active).is_none()
            && let Some((_, preset)) = OLD_NAMES.iter().find(|(old, _)| *old == self.active)
        {
            self.active = preset.name().to_string();
        }
    }

    /// Rejects inconsistent documents before a read is accepted or a write replaces a file.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != WORKSPACE_SCHEMA_VERSION {
            return Err(format!(
                "schema version {} is not supported",
                self.schema_version
            ));
        }
        if self.source_layout().is_none() {
            return Err(format!("active workspace '{}' does not exist", self.active));
        }
        for (index, workspace) in self.custom.iter().enumerate() {
            clean_name(&workspace.name).map_err(|error| error.to_string())?;
            self.ensure_name_free(&workspace.name, Some(index))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn layout_named(&self, name: &str) -> Option<WorkspaceLayout> {
        WORKSPACE_PRESETS
            .into_iter()
            .find(|preset| preset.name() == name)
            .map(WorkspacePreset::layout)
            .or_else(|| {
                self.custom_index(name)
                    .map(|index| self.custom[index].layout.clone())
            })
    }

    fn custom_index(&self, name: &str) -> Option<usize> {
        self.custom
            .iter()
            .position(|workspace| name_key(&workspace.name) == name_key(name))
    }

    fn editable_index(&self, name: &str) -> Result<usize, WorkspaceEditError> {
        self.custom_index(name).ok_or_else(|| {
            WorkspaceEditError::new(format!(
                "'{name}' is not a custom layout. Save the current layout to make one."
            ))
        })
    }

    fn ensure_name_free(
        &self,
        name: &str,
        except: Option<usize>,
    ) -> Result<(), WorkspaceEditError> {
        if WORKSPACE_PRESETS
            .into_iter()
            .any(|preset| name_key(preset.name()) == name_key(name))
            || self.custom.iter().enumerate().any(|(index, workspace)| {
                Some(index) != except && name_key(&workspace.name) == name_key(name)
            })
        {
            return Err(WorkspaceEditError::new(format!(
                "A workspace named '{name}' already exists."
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct WorkspaceEditError {
    message: String,
}

impl WorkspaceEditError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

fn clean_name(name: &str) -> Result<String, WorkspaceEditError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(WorkspaceEditError::new("Enter a workspace name."));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(WorkspaceEditError::new(format!(
            "Workspace names may contain at most {MAX_NAME_CHARS} characters."
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(WorkspaceEditError::new(
            "Workspace names cannot contain control characters.",
        ));
    }
    Ok(name.to_string())
}

fn name_key(name: &str) -> String {
    name.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{WORKSPACE_PRESETS, WidgetKind, WorkspaceDocument, WorkspacePreset};
    use crate::layout_resize;

    #[test]
    fn every_shipped_preset_is_tiled_and_uses_real_widgets() {
        for preset in WORKSPACE_PRESETS {
            let layout = preset.layout();
            assert!(
                layout_resize::is_tiled(&layout),
                "{}: {layout:?}",
                preset.name()
            );
            assert!(preset.description().ends_with('?'));
        }
    }

    #[test]
    fn old_built_in_names_still_load_under_the_new_ones() {
        for (old, preset) in super::OLD_NAMES {
            let mut document = WorkspaceDocument {
                active: old.to_string(),
                ..WorkspaceDocument::default()
            };
            let on_screen = document.layout.clone();
            document.adopt_current_names();
            assert_eq!(document.active, preset.name());
            assert_eq!(document.layout, on_screen);
            assert!(document.validate().is_ok());
        }
    }

    #[test]
    fn a_custom_layout_named_like_a_new_built_in_one_is_kept() {
        let mut layout = WorkspacePreset::DiskOverview.layout();
        layout.hide(WidgetKind::Tree);
        let saved = |name: &str| super::SavedWorkspace {
            name: name.to_string(),
            layout: layout.clone(),
        };
        let mut document = WorkspaceDocument {
            active: "largest FILES".to_string(),
            layout: layout.clone(),
            custom: vec![saved("largest FILES"), saved("Largest files (custom)")],
            ..WorkspaceDocument::default()
        };
        document.adopt_current_names();
        assert!(document.validate().is_ok());
        assert_eq!(document.active, "largest FILES (custom 2)");
        assert_eq!(document.custom[0].layout, layout);
        assert_eq!(document.custom.len(), 2);
        assert!(!document.is_modified());
    }

    #[test]
    fn custom_workspace_create_update_switch_restore_rename_and_delete() {
        let mut document = WorkspaceDocument::default();
        document.switch("Folder explorer").unwrap();
        document.layout.hide(WidgetKind::Tree);
        document.save_current_as("  My analysis  ").unwrap();
        assert_eq!(document.active, "My analysis");
        assert!(!document.is_modified());

        document.layout.show(WidgetKind::Tree);
        assert!(document.is_modified());
        document.restore().unwrap();
        assert!(!document.layout.is_shown(WidgetKind::Tree));

        document.layout.show(WidgetKind::Tree);
        document.update_active().unwrap();
        assert!(!document.is_modified());
        document.rename("My analysis", "Renamed analysis").unwrap();
        document.switch("Disk overview").unwrap();
        document.switch("Renamed analysis").unwrap();
        assert!(document.layout.is_shown(WidgetKind::Tree));

        document.delete("Renamed analysis").unwrap();
        assert_eq!(document.active, "Disk overview");
        assert!(document.custom.is_empty());
    }

    #[test]
    fn renaming_or_deleting_another_workspace_leaves_the_screen_alone() {
        let mut document = WorkspaceDocument::default();
        document.save_current_as("First").unwrap();
        document.save_current_as("Second").unwrap();
        document.layout.hide(WidgetKind::Tree);
        let on_screen = document.layout.clone();

        document.rename("First", "Renamed").unwrap();
        assert_eq!(document.active, "Second");
        document.delete("Renamed").unwrap();
        assert_eq!(document.active, "Second");
        assert_eq!(document.layout, on_screen);
        assert_eq!(document.custom.len(), 1);
        assert!(document.validate().is_ok());
    }

    #[test]
    fn names_are_trimmed_unique_and_presets_are_not_editable() {
        let mut document = WorkspaceDocument::default();
        assert!(document.save_current_as("   ").is_err());
        assert!(document.save_current_as("disk OVERVIEW").is_err());
        document.save_current_as("Mine").unwrap();
        assert!(document.save_current_as("mINE").is_err());
        document.switch("Disk overview").unwrap();
        assert!(document.update_active().is_err());
        assert!(document.rename("Disk overview", "Other").is_err());
        assert!(document.delete("Disk overview").is_err());
    }

    #[test]
    fn validation_rejects_an_active_name_without_a_snapshot() {
        let document = WorkspaceDocument {
            active: "Missing".to_string(),
            ..WorkspaceDocument::default()
        };
        assert!(document.validate().is_err());
    }
}
