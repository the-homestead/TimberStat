//! The application menu bar. gpui-kit's `AppMenuBar` sits inside the `TitleBar`, and its menus
//! come from the shell's state: File, View, Tools and Help, declared with real actions. The
//! menus are rebuilt whenever a checkmark or a disabled state changes, and the bar reloads.

use gpui_kit::component::{GlobalState, TitleBar, menu::AppMenuBar, *};
use gpui_kit::*;
use gpui_kit::{Menu, MenuItem, OwnedMenu};
use timberstat_core::workspace::{
    WidgetKind,
    saved::{WORKSPACE_PRESETS, WorkspacePreset},
};
use timberstat_export::ExportFormat;

use super::{Shell, widgets::*};

actions!(
    timberstat_menu,
    [
        StartDuplicates,
        StopScan,
        OpenLogFolder,
        ShowDiskOverview,
        ShowLargestFiles,
        ShowOldFiles,
        ShowChanges,
        ShowFolderExplorer,
        ShowDuplicates,
        ShowFileTypes,
        ShowDeveloperStorage,
        ToggleTree,
        ToggleSummary,
        ToggleExtensions,
        ToggleTreemap,
        ToggleSunburst,
        TogglePie,
        ToggleDuplicates,
        ToggleCompare,
        ToggleArchive,
        ToggleDevStorage,
        ToggleSliceDice,
        ToggleBinaryTreemap,
        ToggleIcicle,
        ToggleCirclePacking,
        ToggleHeatmap,
        ToggleTimeline,
        ToggleComposition,
        ToggleLargestFiles,
        ResetLayout,
        UndoLayout,
        UninstallPrograms,
        ManageWorkspaces,
        StartTour,
        ShowChangelog,
        ShowAbout,
        ToggleDarkTheme,
        OpenSettings,
        OpenScanFolder,
        SaveScan,
        ScanFolders,
        OpenScanHistory,
        FindFiles,
        ExportScanJson,
        ExportScanCsv,
        ImportScan,
        VerifyChecksums,
        RestoreFromBin,
        GoBack,
        GoForward,
        OpenPlaces,
        MarkAllHere,
        InvertMarks,
        ClearMarks,
        ShowShortcuts,
        FocusSearch,
        RefreshScan,
        GoUp,
        MarkSelected,
        DeleteSelected,
        PropertiesSelected,
        RevealSelected,
        CycleColors,
        CycleLegend,
        ToggleBasis,
        ToggleHidden,
        DepthLess,
        DepthMore,
        ZoomReset,
        AddWidget,
        MenuSection,
        Quit
    ]
);

/// The state the menus depend on. When it changes, the menus are rebuilt and the bar reloads.
fn signature(shell: &Shell, dark: bool) -> String {
    let shown: Vec<bool> = WidgetKind::ALL
        .into_iter()
        .map(|kind| shell.layout.is_shown(kind))
        .collect();
    format!(
        "{}|{:?}|{}|{}|{}|{}|{}",
        shell.workspaces.document().active,
        shown,
        shell.is_busy(),
        dark,
        shell.scan_root.is_some(),
        shell.tree.is_some(),
        shell.scan_io.imported
    ) + &format!(
        "|{}{}{}",
        shell.nav.can_go_back(),
        shell.nav.can_go_forward(),
        shell.nav.marked.is_empty()
    )
}

fn loaded_tree(shell: &Shell) -> bool {
    shell.tree.is_some() && !shell.scan_io.imported
}

fn preset_item(shell: &Shell, preset: WorkspacePreset) -> MenuItem {
    let active = shell.workspaces.document().active == preset.name();
    let item = match preset {
        WorkspacePreset::DiskOverview => MenuItem::action(preset.name(), ShowDiskOverview),
        WorkspacePreset::LargestFiles => MenuItem::action(preset.name(), ShowLargestFiles),
        WorkspacePreset::OldFiles => MenuItem::action(preset.name(), ShowOldFiles),
        WorkspacePreset::Changes => MenuItem::action(preset.name(), ShowChanges),
        WorkspacePreset::FolderExplorer => MenuItem::action(preset.name(), ShowFolderExplorer),
        WorkspacePreset::Duplicates => MenuItem::action(preset.name(), ShowDuplicates),
        WorkspacePreset::FileTypes => MenuItem::action(preset.name(), ShowFileTypes),
        WorkspacePreset::DeveloperStorage => MenuItem::action(preset.name(), ShowDeveloperStorage),
    };
    item.checked(active)
}

fn widget_item(shell: &Shell, kind: WidgetKind) -> MenuItem {
    let shown = shell.layout.is_shown(kind);
    let item = match kind {
        WidgetKind::Tree => MenuItem::action(kind.title(), ToggleTree),
        WidgetKind::Summary => MenuItem::action(kind.title(), ToggleSummary),
        WidgetKind::Extensions => MenuItem::action(kind.title(), ToggleExtensions),
        WidgetKind::Treemap => MenuItem::action(kind.title(), ToggleTreemap),
        WidgetKind::Sunburst => MenuItem::action(kind.title(), ToggleSunburst),
        WidgetKind::Pie => MenuItem::action(kind.title(), TogglePie),
        WidgetKind::Duplicates => MenuItem::action(kind.title(), ToggleDuplicates),
        WidgetKind::Compare => MenuItem::action(kind.title(), ToggleCompare),
        WidgetKind::Archive => MenuItem::action(kind.title(), ToggleArchive),
        WidgetKind::DevStorage => MenuItem::action(kind.title(), ToggleDevStorage),
        WidgetKind::SliceDice => MenuItem::action(kind.title(), ToggleSliceDice),
        WidgetKind::BinaryTreemap => MenuItem::action(kind.title(), ToggleBinaryTreemap),
        WidgetKind::Icicle => MenuItem::action(kind.title(), ToggleIcicle),
        WidgetKind::CirclePacking => MenuItem::action(kind.title(), ToggleCirclePacking),
        WidgetKind::Heatmap => MenuItem::action(kind.title(), ToggleHeatmap),
        WidgetKind::Timeline => MenuItem::action(kind.title(), ToggleTimeline),
        WidgetKind::Composition => MenuItem::action(kind.title(), ToggleComposition),
        WidgetKind::LargestFiles => MenuItem::action(kind.title(), ToggleLargestFiles),
    };
    item.checked(shown)
}

/// A muted section heading inside a menu. It is deliberately disabled: it labels the group and
/// cannot be invoked.
fn section(label: &str) -> MenuItem {
    MenuItem::action(label, MenuSection).disabled(true)
}

fn widgets_menu(shell: &Shell) -> Menu {
    let files = [
        WidgetKind::Tree,
        WidgetKind::Summary,
        WidgetKind::LargestFiles,
        WidgetKind::Extensions,
    ];
    let data = [
        WidgetKind::Duplicates,
        WidgetKind::Compare,
        WidgetKind::Archive,
        WidgetKind::DevStorage,
    ];
    let charts = [
        WidgetKind::Treemap,
        WidgetKind::Sunburst,
        WidgetKind::Pie,
        WidgetKind::SliceDice,
        WidgetKind::BinaryTreemap,
        WidgetKind::Icicle,
        WidgetKind::CirclePacking,
    ];
    let insights = [
        WidgetKind::Heatmap,
        WidgetKind::Timeline,
        WidgetKind::Composition,
    ];
    let mut items = vec![section("Files")];
    items.extend(files.into_iter().map(|kind| widget_item(shell, kind)));
    items.push(MenuItem::separator());
    items.push(section("Data"));
    items.extend(data.into_iter().map(|kind| widget_item(shell, kind)));
    items.push(MenuItem::separator());
    items.push(section("Charts"));
    items.extend(charts.into_iter().map(|kind| widget_item(shell, kind)));
    items.push(MenuItem::separator());
    items.push(section("Insights"));
    items.extend(insights.into_iter().map(|kind| widget_item(shell, kind)));
    items.push(MenuItem::separator());
    items.push(MenuItem::action("Add Widget", AddWidget));
    Menu {
        name: "Widgets".into(),
        items,
        disabled: false,
    }
}

fn menus(shell: &Shell, dark: bool) -> Vec<OwnedMenu> {
    let busy = shell.is_busy();
    let no_root = shell.scan_root.is_none();
    let loaded = shell.tree.is_some();
    let file = Menu {
        name: "File".into(),
        items: vec![
            MenuItem::action("Find duplicates", StartDuplicates).disabled(busy),
            MenuItem::action("Stop scan", StopScan).disabled(!busy),
            MenuItem::separator(),
            MenuItem::action("Export scan as JSON", ExportScanJson).disabled(busy || !loaded),
            MenuItem::action("Export scan as CSV", ExportScanCsv).disabled(busy || !loaded),
            MenuItem::action("Scan folders…", ScanFolders).disabled(busy),
            MenuItem::action("Import scan…", ImportScan).disabled(busy),
            MenuItem::separator(),
            MenuItem::action("Open scanned folder", OpenScanFolder).disabled(no_root),
            MenuItem::action("Save scan", SaveScan).disabled(busy || no_root),
            MenuItem::action("Scan history…", OpenScanHistory).disabled(busy),
            MenuItem::separator(),
            MenuItem::action("Exit", Quit),
        ],
        disabled: false,
    };
    let workspaces = Menu {
        name: "Workspaces".into(),
        items: WORKSPACE_PRESETS
            .into_iter()
            .map(|preset| preset_item(shell, preset))
            .collect(),
        disabled: false,
    };
    let view_items = vec![
        MenuItem::action("Back", GoBack).disabled(!shell.nav.can_go_back()),
        MenuItem::action("Forward", GoForward).disabled(!shell.nav.can_go_forward()),
        MenuItem::action("Places…", OpenPlaces),
        MenuItem::separator(),
        MenuItem::submenu(workspaces),
        MenuItem::submenu(widgets_menu(shell)),
        MenuItem::separator(),
        MenuItem::action("Undo layout", UndoLayout).disabled(shell.layout_undo.is_empty()),
        MenuItem::action("Reset layout", ResetLayout),
        MenuItem::action("Manage workspaces…", ManageWorkspaces),
        MenuItem::separator(),
        MenuItem::action("Dark theme", ToggleDarkTheme).checked(dark),
    ];
    let view = Menu {
        name: "View".into(),
        items: view_items,
        disabled: false,
    };
    let tools = Menu {
        name: "Tools".into(),
        items: vec![
            MenuItem::action("Command palette…", crate::OpenCommandPalette),
            MenuItem::action("Keyboard shortcuts…", ShowShortcuts),
            MenuItem::action("Find files…", FindFiles),
            MenuItem::action("Mark all in folder", MarkAllHere).disabled(!loaded_tree(shell)),
            MenuItem::action("Invert marks in folder", InvertMarks).disabled(!loaded_tree(shell)),
            MenuItem::action("Clear marks", ClearMarks).disabled(shell.nav.marked.is_empty()),
            MenuItem::action("Verify checksum manifest…", VerifyChecksums),
            MenuItem::action(
                format!("Restore from {}…", crate::platform::TRASH_NAME),
                RestoreFromBin,
            )
            .disabled(shell.is_busy()),
            MenuItem::action("Uninstall programs…", UninstallPrograms).disabled(shell.is_busy()),
            MenuItem::action("Settings…", OpenSettings),
        ],
        disabled: false,
    };
    let help = Menu {
        name: "Help".into(),
        items: vec![
            MenuItem::action("Take the tour", StartTour),
            MenuItem::action("Changelog…", ShowChangelog),
            MenuItem::action("Open log folder", OpenLogFolder),
            MenuItem::separator(),
            MenuItem::action("About TimberStat…", ShowAbout),
        ],
        disabled: false,
    };
    [file, view, tools, help]
        .into_iter()
        .map(Menu::owned)
        .collect()
}

impl Shell {
    /// Opens the search box and puts the cursor in it.
    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_search(window, cx);
        if let Some(input) = self.search_input.as_ref() {
            input.focus_handle(cx).focus(window, cx);
        }
    }

    /// Rebuilds the menus when their state changed, creates the bar on first use, and returns it.
    pub(super) fn menu_bar(&mut self, cx: &mut Context<Self>) -> Entity<AppMenuBar> {
        let dark = cx.theme().is_dark();
        let sig = signature(self, dark);
        if self.menu_signature != sig {
            self.menu_signature = sig;
            GlobalState::global_mut(cx).set_app_menus(menus(self, dark));
            // Reload after this frame. Reloading during render replaces the menu entities while
            // the bar is being painted, and the open popup's state is lost.
            if let Some(bar) = self.menu_bar.clone() {
                cx.defer(move |cx| bar.update(cx, |bar, cx| bar.reload(cx)));
            }
        }
        match self.menu_bar.clone() {
            Some(bar) => bar,
            None => {
                let bar = AppMenuBar::new(cx);
                self.menu_bar = Some(bar.clone());
                bar
            }
        }
    }

    /// Opens the workspace management dialog: presets, custom workspaces, save, rename, delete.
    pub(super) fn open_manage_workspaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::workspace_manager::ensure_input(self, window, cx);
        self.workspaces.reset_dialog();
        let handle = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let p = Palette::from_app(cx);
            let section = super::workspace_menu::section(handle.read(cx), p, handle.clone());
            dialog.title("Workspaces").w(px(640.)).child(section)
        });
    }
}

/// The title bar: gpui-kit's menu bar on the left. The TitleBar draws the window controls and
/// moves the window when its empty space is dragged.
pub(super) fn title_bar(shell: &mut Shell, cx: &mut Context<Shell>) -> TitleBar {
    let bar = shell.menu_bar(cx);
    let anchor = super::tour::anchor(shell, super::tour::Target::Menus);
    TitleBar::new().child(
        div()
            .relative()
            .flex()
            .items_center()
            .child(bar)
            .children(anchor),
    )
}

/// Action handlers for the menu bar. Each item reaches the same shell code as the toolbar.
pub(super) fn bind(root: Div, cx: &mut Context<Shell>) -> Div {
    root.on_action(cx.listener(|s: &mut Shell, _: &StartDuplicates, _, c| s.start_duplicates(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &StopScan, _, c| s.cancel_walk(c)))
        .on_action(
            cx.listener(|s: &mut Shell, _: &VerifyChecksums, _, c| s.verify_manifest_prompt(c)),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &RestoreFromBin, _, c| s.open_restore(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &UninstallPrograms, _, c| s.open_uninstall(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &GoBack, _, c| s.go_back(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &GoForward, _, c| s.go_forward(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &OpenPlaces, w, c| {
            s.open_places(w, c);
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &StartTour, w, c| s.start_tour(w, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowChangelog, w, c| {
            s.open_changelog(w, c);
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowAbout, w, c| s.open_about(w, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &MarkAllHere, _, c| s.mark_all_here(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &InvertMarks, _, c| s.invert_marks_here(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ClearMarks, _, c| s.clear_marks(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowShortcuts, w, c| s.open_shortcuts(w, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &FocusSearch, w, c| s.focus_search(w, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &RefreshScan, _, c| s.refresh_scan(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &GoUp, _, c| s.go_up(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &MarkSelected, _, c| s.mark_selected(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &DeleteSelected, _, c| s.delete_selected(c)))
        .on_action(
            cx.listener(|s: &mut Shell, _: &PropertiesSelected, _, c| s.properties_selected(c)),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &RevealSelected, _, c| s.reveal_selected(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &CycleColors, _, c| s.cycle_color_mode(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &CycleLegend, _, c| s.cycle_treemap_legend(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleBasis, _, c| s.toggle_basis(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleHidden, _, c| s.toggle_tree_hidden(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &DepthLess, _, c| s.zoom_by(-1, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &DepthMore, _, c| s.zoom_by(1, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ZoomReset, _, c| s.reset_zoom(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &AddWidget, _, c| s.add_widget(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &OpenLogFolder, _, _| {
            if let Err(error) = crate::open::open_folder(&s.log_dir) {
                tracing::error!(%error, "could not open the log folder");
            }
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowLargestFiles, _, c| {
            s.switch_workspace(WorkspacePreset::LargestFiles.name(), c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowOldFiles, _, c| {
            s.switch_workspace(WorkspacePreset::OldFiles.name(), c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowChanges, _, c| {
            s.switch_workspace(WorkspacePreset::Changes.name(), c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowDiskOverview, _, c| {
            s.switch_workspace(WorkspacePreset::DiskOverview.name(), c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowFolderExplorer, _, c| {
            s.switch_workspace(WorkspacePreset::FolderExplorer.name(), c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ShowDuplicates, _, c| {
            s.switch_workspace(WorkspacePreset::Duplicates.name(), c)
        }))
        .on_action(
            cx.listener(|s: &mut Shell, _: &ShowDeveloperStorage, _, c| {
                s.switch_workspace(WorkspacePreset::DeveloperStorage.name(), c)
            }),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &ShowFileTypes, _, c| {
            s.switch_workspace(WorkspacePreset::FileTypes.name(), c)
        }))
        .on_action(
            cx.listener(|s: &mut Shell, _: &ToggleTree, _, c| s.toggle_widget(WidgetKind::Tree, c)),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleSummary, _, c| {
            s.toggle_widget(WidgetKind::Summary, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleExtensions, _, c| {
            s.toggle_widget(WidgetKind::Extensions, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleTreemap, _, c| {
            s.toggle_widget(WidgetKind::Treemap, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleSunburst, _, c| {
            s.toggle_widget(WidgetKind::Sunburst, c)
        }))
        .on_action(
            cx.listener(|s: &mut Shell, _: &TogglePie, _, c| s.toggle_widget(WidgetKind::Pie, c)),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleCompare, _, c| {
            s.toggle_widget(WidgetKind::Compare, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleDuplicates, _, c| {
            s.toggle_widget(WidgetKind::Duplicates, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleArchive, _, c| {
            s.toggle_widget(WidgetKind::Archive, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleDevStorage, _, c| {
            s.toggle_widget(WidgetKind::DevStorage, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleSliceDice, _, c| {
            s.toggle_widget(WidgetKind::SliceDice, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleBinaryTreemap, _, c| {
            s.toggle_widget(WidgetKind::BinaryTreemap, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleIcicle, _, c| {
            s.toggle_widget(WidgetKind::Icicle, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleHeatmap, _, c| {
            s.toggle_widget(WidgetKind::Heatmap, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleTimeline, _, c| {
            s.toggle_widget(WidgetKind::Timeline, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleLargestFiles, _, c| {
            s.toggle_widget(WidgetKind::LargestFiles, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleComposition, _, c| {
            s.toggle_widget(WidgetKind::Composition, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ToggleCirclePacking, _, c| {
            s.toggle_widget(WidgetKind::CirclePacking, c)
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &ResetLayout, _, c| s.reset_layout(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &UndoLayout, _, c| s.undo_layout(c)))
        .on_action(
            cx.listener(|s: &mut Shell, _: &ManageWorkspaces, window, c| {
                s.open_manage_workspaces(window, c)
            }),
        )
        .on_action(
            cx.listener(|_: &mut Shell, _: &ToggleDarkTheme, _, c| crate::theme::toggle_theme(c)),
        )
        .on_action(
            cx.listener(|s: &mut Shell, _: &OpenSettings, window, c| s.open_settings(window, c)),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &OpenScanFolder, _, _| {
            if let Some(root) = s.scan_root.as_ref()
                && let Err(error) = crate::open::open_folder(root)
            {
                tracing::error!(%error, path = %root.display(), "could not open scan directory");
            }
        }))
        .on_action(cx.listener(|s: &mut Shell, _: &SaveScan, _, c| s.save_scan(c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ScanFolders, _, c| s.scan_folders(c)))
        .on_action(
            cx.listener(|s: &mut Shell, _: &OpenScanHistory, window, c| {
                s.open_scan_history(window, c)
            }),
        )
        .on_action(cx.listener(|s: &mut Shell, _: &FindFiles, window, c| s.focus_search(window, c)))
        .on_action(cx.listener(|s: &mut Shell, _: &ExportScanJson, _, c| {
            s.export_scan(ExportFormat::Json, c)
        }))
        .on_action(
            cx.listener(|s: &mut Shell, _: &ExportScanCsv, _, c| {
                s.export_scan(ExportFormat::Csv, c)
            }),
        )
        .on_action(
            cx.listener(|s: &mut Shell, _: &ImportScan, window, c| s.open_import_dialog(window, c)),
        )
        .on_action(cx.listener(|_: &mut Shell, _: &Quit, _, c| c.quit()))
}

#[cfg(test)]
#[path = "menubar_tests.rs"]
mod tests;
