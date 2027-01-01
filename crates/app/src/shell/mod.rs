//! Main window state. Rendering and interaction live in focused sibling modules.

mod about;
mod actions;
mod analysis;
mod archive_state;
mod archive_view;
mod changelog;
mod circles;
mod color_pickers;
mod compare_ui;
mod compare_view;
mod config_watch;
mod dev_storage_view;
mod duplicates;
mod duplicates_view;
mod empty_state;
mod explorer_menu;
mod export_view;
mod extensions_view;
#[path = "../fileops_ui/mod.rs"]
mod fileops_ui;
mod files_tree;
mod history_view;
mod icicle;
mod insights_view;
mod item_focus;
pub(crate) mod keymap;
mod largest_view;
mod last_scan;
#[cfg(test)]
mod last_scan_tests;
mod live;
mod menu;
mod menubar;
mod navigation;
mod palette;
mod places;
mod render;
#[cfg(test)]
mod render_tests;
mod results;
mod rings;
mod scan_actions;
mod scan_io;
mod scanning;
mod search_tools;
mod settings;
mod settings_theme;
mod shortcuts;
#[cfg(test)]
mod start_folder_tests;
mod toolbar;
mod tools;
mod tour;
mod tree_columns;
mod tree_control;
mod tree_marks;
#[cfg(test)]
mod tree_marks_tests;
mod treemap;
mod update_ui;
mod views;
mod widget_bodies;
mod widgets;
mod workspace;
mod workspace_bar;
mod workspace_cards;
mod workspace_manager;
mod workspace_menu;

pub use explorer_menu::uninstall_helper_main as remove_explorer_menu_main;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};

use gpui_kit::Subscription;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tree::TreeState;
use gpui_kit::*;
use timberstat_core::{
    relayout::RelayoutMode, view_depth::clamp_view_depth, workspace::WorkspaceLayout,
};
use timberstat_filesystem::{FileTree, NodeId};
use timberstat_ntfs::{SummaryProgress, VolumeSummary};
use timberstat_scan_history::ScanProvenance;
use timberstat_scanner::CancelToken;

use crate::{explore::Basis, scan::ScanSummary, search::Query};
use live::{ChartTweens, LiveTween, SnapshotSlot};
use tree_columns::TreeColumns;
use workspace::DragStart;

const PROGRESS_REFRESH: Duration = Duration::from_millis(200);
/// How many zoom steps either way the graph header can move the detail level.
const ZOOM_STEPS: i32 = 3;

/// What the window is showing.
pub enum Phase {
    Idle,
    /// Asking Windows whether the drive is a spinning disk, before its scan starts.
    Checking {
        drive: PathBuf,
    },
    Walking {
        root: PathBuf,
        entries: Arc<AtomicU64>,
        cancel: CancelToken,
        /// Pauses and resumes this walk. Shared with the walk's options.
        pause: timberstat_scanner::PauseToken,
    },
    Elevated {
        drive: PathBuf,
        granted: bool,
        stage: Option<SummaryProgress>,
    },
    Walked(ScanSummary),
    /// A saved scan reopened from the Scan history dialog, with the time it was saved.
    Reopened(ScanSummary, String),
    FastDone(VolumeSummary),
    /// A tree was read from a JSON export. It is the snapshot on screen until the next scan.
    Imported(ScanSummary),
    /// An export or import is reading or writing a file. Busy until it ends.
    Busy {
        title: &'static str,
        file: String,
    },
    /// The result of an export or import that leaves no tree to show.
    Notice {
        title: String,
        message: String,
    },
    Cancelled(PathBuf),
    Failed {
        drive: String,
        message: String,
    },
}

/// What a right-click menu was opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTarget {
    /// A tile, arc or tree row.
    Node(NodeId),
    /// The Files tree's column header.
    TreeColumns,
}

/// A right-click menu: what it acts on, and where the pointer was.
pub struct ContextMenu {
    pub target: MenuTarget,
    pub at: Point<Pixels>,
    pub popup: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
}

pub struct Shell {
    volumes: Vec<PathBuf>,
    phase: Phase,
    fast_mode: bool,
    /// Each drive's chosen scan mode, by letter.
    drive_modes: std::collections::BTreeMap<String, timberstat_core::scan_mode::ScanModeChoice>,
    /// Whether each drive is a spinning disk, found once per session by the background probe.
    hdd_cache: std::collections::HashMap<char, bool>,
    log_dir: PathBuf,
    /// The tree from the last walk, shared by the views.
    tree: Option<Arc<FileTree>>,
    /// Absolute root used to turn tree-relative paths into file-operation paths.
    scan_root: Option<PathBuf>,
    tree_state: Option<Entity<TreeState>>,
    /// Folders open in the Files tree. Only open folders get their children built.
    tree_expanded: std::collections::HashSet<timberstat_filesystem::NodeId>,
    tree_sort: crate::tree_model::Sort,
    tree_show_hidden: bool,
    /// Keeps the subscription that turns tree open and close events into rebuilds.
    tree_sub: Option<Subscription>,
    /// The row to select in the next tree build, set when a rescan keeps the view.
    tree_restore_select: Option<timberstat_filesystem::NodeId>,
    /// The Files view to keep through a rescan of the same folder.
    pending_view: Option<tree_control::PendingView>,
    focus: NodeId,
    sunburst_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    sunburst_hover: Option<(NodeId, Point<Pixels>)>,
    /// The node under the pointer in the tree or a graph, and the pointer's window position.
    node_hover: Option<(NodeId, Point<Pixels>)>,
    /// Keyboard focus handles for treemap tiles and sunburst legend rows.
    item_focus: item_focus::ItemFocus,
    basis: Basis,
    /// Optional second visualization shown beside the current graph (compare mode).
    /// Sunburst rings and treemap depth from the config, before zoom is applied.
    rings_base: u32,
    depth_base: u32,
    /// Detail steps the zoom control has moved from the configured depth.
    zoom: i32,
    /// Result of the last export or refresh, shown on the tree status line.
    view_note: Option<String>,
    /// The outcome of the last graph export, shown in the status bar.
    export_note: Option<String>,
    /// Recomputed only when the focus, basis or tree changes, never per frame.
    extension_totals: Arc<Vec<crate::extensions::ExtensionTotal>>,
    /// The developer storage report for the installed tree. Built once per tree, never per frame.
    dev_storage: Option<Arc<timberstat_dev_storage::DevStorageReport>>,
    /// Computes `extension_totals` off the UI thread. Dropping it cancels the computation.
    extensions_task: Option<Task<()>>,
    /// Heatmap, timeline and composition figures for the focus. `None` while they are computed.
    insights: Option<Arc<crate::insights::Insights>>,
    insights_task: Option<Task<()>>,
    largest: largest_view::LargestUi,
    /// Builds `dev_storage` off the UI thread. `Some` while the analysis runs.
    dev_storage_task: Option<Task<()>>,
    /// The shell's own focus. Menu-bar and popup actions are sent to whatever holds focus when
    /// the menu opens; with nothing focused they never reached the shell's action listeners.
    key_focus: FocusHandle,
    /// File types every walk leaves out, without the dot. Saved in config.json.
    exclude_extensions: Vec<String>,
    /// Folders every walk leaves out. Saved in config.json.
    exclude_paths: Vec<PathBuf>,
    /// Folder names skipped wherever they appear. Saved in config.json.
    exclude_folder_names: Vec<String>,
    /// Directory-listing worker threads; 0 means automatic.
    scan_threads: u32,
    /// Leave out hidden and system entries.
    skip_hidden: bool,
    /// Count each hard-linked file once.
    track_hardlinks: bool,
    /// Skip common Windows system/junk folders.
    skip_common_folders: bool,
    ui_scale: f32,
    layout: WorkspaceLayout,
    workspaces: workspace_manager::WorkspaceUi,
    drag_start: Option<DragStart>,
    /// The widget being moved, its current target, and the pointer's last position.
    drag_kind: Option<timberstat_core::workspace::WidgetKind>,
    drag_target: Option<timberstat_core::workspace::WidgetKind>,
    drag_zone: Option<timberstat_core::workspace::DropZone>,
    drag_pos: Point<Pixels>,
    /// True once the pointer has actually moved, so a plain click shows no preview.
    drag_moved: bool,
    /// The layout a move will commit on release. `None` for a live resize.
    pending_move: Option<WorkspaceLayout>,
    workspace_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    widget_rooms: Rc<RefCell<HashMap<timberstat_core::workspace::WidgetKind, (f32, f32)>>>,
    menu_bar: Option<gpui_kit::Entity<gpui_kit::component::menu::AppMenuBar>>,
    menu_signature: String,
    palette: palette::PaletteUi,
    layout_dirty: bool,
    /// Layout states before the last change, for undo.
    layout_undo: Vec<WorkspaceLayout>,
    /// A focus handle per widget header, so the keyboard can move widgets.
    widget_focus: RefCell<HashMap<timberstat_core::workspace::WidgetKind, FocusHandle>>,
    layout_save: Option<Task<()>>,
    selected: Option<NodeId>,
    menu: Option<ContextMenu>,
    search_input: Option<Entity<InputState>>,
    _search_sub: Option<Subscription>,
    /// The `hash:` term's checksum job and its result.
    hash_search: search_tools::HashSearch,
    /// Saved searches and the recent-search history, shown beside the search box.
    searches: search_tools::SearchesUi,
    /// Marked items, back/forward history, bookmarks and recent folders.
    nav: navigation::NavigationUi,
    query: Query,
    /// Dropping the running task cancels it, so it lives here.
    task: Option<Task<()>>,
    delete: fileops_ui::DeleteUi,
    transfer: fileops_ui::TransferUi,
    rename: fileops_ui::RenameUi,
    clipboard: fileops_ui::ClipboardUi,
    dup: duplicates::DupUi,
    /// Scan comparison: the snapshot list, the picked pair, and the diff and trend results.
    compare: compare_ui::CompareUi,
    /// Provenance of the tree on screen. Saved with the scan by Save scan.
    provenance: Option<ScanProvenance>,
    last_scan: last_scan::LastScanUi,
    history: history_view::HistoryUi,
    /// The update notice: the release check, its footer entry and the update dialog.
    update: update_ui::UpdateUi,
    archive: archive_state::ArchiveUi,
    /// Properties, checksum manifests, archive extract/add and Recycle Bin restore dialogs.
    tools: tools::ToolsUi,
    scan_io: scan_io::ScanIoUi,
    /// How often the live charts relayout while a walk runs. Saved in config.json.
    relayout: RelayoutMode,
    /// The newest partly built tree from the walk, drawn by the charts until the scan ends.
    live_tree: Option<Arc<FileTree>>,
    /// Where the walk leaves its next snapshot. `None` outside a walk.
    live_slot: Option<SnapshotSlot>,
    /// Geometry tweens for the live charts. Cleared when the walk ends.
    chart_tweens: RefCell<ChartTweens>,
    /// Keeps the frame loop that runs while a tween moves. Dropping it stops the loop.
    tween_task: Option<Task<()>>,
    /// Live charts jump to each layout instead of animating. Saved in config.json.
    reduced_motion: bool,
    /// Detailed debug logging is enabled (Settings > Diagnostics).
    debug_logging: bool,
    /// What the treemap's colors mean. Saved in config.json.
    color_mode: timberstat_core::config::ColorMode,
    /// The palette and kind colors the user chose. Saved in config.json.
    treemap_colors: timberstat_core::config::TreemapColors,
    /// Where the treemap's color key is drawn. Saved in config.json.
    treemap_legend: timberstat_core::config::LegendPosition,
    /// The corner of the delete card. Saved in config.json.
    delete_card_corner: timberstat_core::config::CardCorner,
    /// `treemap_colors` resolved for drawing; rebuilt whenever they change.
    pub(super) treemap_scheme: Arc<treemap::color::Scheme>,
    /// The Settings color pickers, created the first time Settings opens.
    color_pickers: Option<color_pickers::ColorPickers>,
    /// Keeps the picker change handlers alive.
    color_subscriptions: Vec<Subscription>,
    /// Free bytes of the scanned drive when the scan root is a whole drive, for the treemap.
    drive_free: Option<u64>,
    /// The keyboard shortcut list and editor.
    shortcuts: shortcuts::ShortcutsUi,
    /// The tour, while it is open.
    tour: Option<tour::Tour>,
    /// Re-reads config.json when it changes on disk. Dropping it stops the watch.
    config_watch: Option<Task<()>>,
    /// Widths of the Files tree's columns. Saved in config.json.
    tree_columns: TreeColumns,
}

/// A base count moved by `zoom` steps, never below one level.
fn stepped(base: u32, zoom: i32) -> u32 {
    (base as i32 + zoom).max(1) as u32
}

/// The scan settings read from config.json when the window opens.
#[derive(Clone, Default)]
pub struct ScanSettings {
    /// File types every walk leaves out, without the dot.
    pub exclude_extensions: Vec<String>,
    /// Folders every walk leaves out, with everything beneath them.
    pub exclude_paths: Vec<PathBuf>,
    /// Folder names every walk leaves out wherever they appear.
    pub exclude_folder_names: Vec<String>,
    /// Directory-listing worker threads; 0 means automatic.
    pub scan_threads: u32,
    /// Leave out hidden and system entries.
    pub skip_hidden: bool,
    /// Count each hard-linked file once.
    pub track_hardlinks: bool,
    /// Skip common Windows system/junk folders.
    pub skip_common_folders: bool,
}

/// What a new window's shell starts from besides its layout.
pub struct ShellStart {
    pub scan: ScanSettings,
    /// The shell's keyboard focus, so menu actions always reach it.
    pub key_focus: FocusHandle,
    pub saved_searches: Vec<timberstat_core::config::SavedSearch>,
    pub search_history: Vec<String>,
    pub bookmarks: Vec<PathBuf>,
    pub recent_locations: Vec<PathBuf>,
    pub reduced_motion: bool,
    pub debug_logging: bool,
    pub color_mode: timberstat_core::config::ColorMode,
    pub treemap_colors: timberstat_core::config::TreemapColors,
    pub treemap_legend: timberstat_core::config::LegendPosition,
    pub delete_card_corner: timberstat_core::config::CardCorner,
    pub shortcuts: std::collections::BTreeMap<String, String>,
    /// Widths of the Files tree's columns, read from config.json.
    pub tree_column_widths: Vec<f32>,
    /// Which Files tree columns are shown, read from config.json.
    pub tree_column_visibility: Vec<bool>,
    /// Keep the last Fast scan, and reopen it at launch.
    pub keep_last_scan: bool,
}

/// The chart settings read from config.json when the window opens.
#[derive(Clone, Copy)]
pub struct ChartConfig {
    /// Rings the sunburst draws before any zoom.
    pub sunburst_rings: u32,
    /// Levels the treemap nests before any zoom.
    pub treemap_depth: u32,
    /// How often the live charts relayout while a walk runs.
    pub relayout: RelayoutMode,
}

impl Shell {
    pub fn new(
        volumes: Vec<PathBuf>,
        log_dir: PathBuf,
        layout: WorkspaceLayout,
        ui_scale: f32,
        drive_modes: std::collections::BTreeMap<String, timberstat_core::scan_mode::ScanModeChoice>,
        charts: ChartConfig,
        start: ShellStart,
    ) -> Self {
        #[cfg(test)]
        render_tests::isolate_user_files();
        let (workspaces, layout) = workspace_manager::WorkspaceUi::restore(layout);
        Self {
            volumes,
            phase: Phase::Idle,
            fast_mode: false,
            drive_modes,
            rings_base: clamp_view_depth(charts.sunburst_rings),
            depth_base: clamp_view_depth(charts.treemap_depth),
            zoom: 0,
            view_note: None,
            export_note: None,
            hdd_cache: Default::default(),
            log_dir,
            tree: None,
            scan_root: None,
            tree_state: None,
            tree_expanded: std::collections::HashSet::new(),
            tree_sort: crate::tree_model::Sort::default(),
            tree_show_hidden: false,
            tree_sub: None,
            tree_restore_select: None,
            pending_view: None,
            focus: NodeId::ROOT,
            sunburst_bounds: Rc::new(Cell::new(None)),
            sunburst_hover: None,
            node_hover: None,
            item_focus: Default::default(),
            basis: Basis::Logical,
            extension_totals: Arc::new(Vec::new()),
            dev_storage: None,
            extensions_task: None,
            insights: None,
            insights_task: None,
            largest: Default::default(),
            dev_storage_task: None,
            key_focus: start.key_focus,
            exclude_extensions: start.scan.exclude_extensions,
            exclude_paths: start.scan.exclude_paths,
            exclude_folder_names: start.scan.exclude_folder_names,
            scan_threads: start.scan.scan_threads,
            skip_hidden: start.scan.skip_hidden,
            track_hardlinks: start.scan.track_hardlinks,
            skip_common_folders: start.scan.skip_common_folders,
            ui_scale: timberstat_core::config::clamp_ui_scale(ui_scale),
            layout,
            workspaces,
            drag_start: None,
            drag_kind: None,
            drag_target: None,
            drag_zone: None,
            drag_pos: point(px(0.), px(0.)),
            drag_moved: false,
            pending_move: None,
            workspace_bounds: Rc::new(Cell::new(None)),
            widget_rooms: Rc::new(RefCell::new(HashMap::new())),
            menu_bar: None,
            menu_signature: String::new(),
            palette: palette::PaletteUi::default(),
            layout_dirty: false,
            layout_undo: Vec::new(),
            widget_focus: RefCell::new(HashMap::new()),
            layout_save: None,
            selected: None,
            menu: None,
            search_input: None,
            _search_sub: None,
            hash_search: Default::default(),
            nav: navigation::NavigationUi::new(start.bookmarks, start.recent_locations),
            searches: search_tools::SearchesUi {
                open: false,
                saved: start.saved_searches,
                history: start.search_history,
            },
            query: Query::default(),
            task: None,
            delete: fileops_ui::DeleteUi::default(),
            transfer: fileops_ui::TransferUi::default(),
            rename: fileops_ui::RenameUi::default(),
            clipboard: fileops_ui::ClipboardUi::default(),
            dup: duplicates::DupUi::default(),
            compare: compare_ui::CompareUi::default(),
            provenance: None,
            last_scan: last_scan::LastScanUi::new(start.keep_last_scan),
            history: history_view::HistoryUi::default(),
            update: update_ui::UpdateUi::default(),
            archive: archive_state::ArchiveUi::default(),
            tools: tools::ToolsUi::default(),
            scan_io: scan_io::ScanIoUi::default(),
            relayout: charts.relayout,
            live_tree: None,
            live_slot: None,
            chart_tweens: RefCell::new(ChartTweens::default()),
            tween_task: None,
            reduced_motion: start.reduced_motion,
            debug_logging: start.debug_logging,
            color_mode: start.color_mode,
            treemap_legend: start.treemap_legend,
            delete_card_corner: start.delete_card_corner,
            treemap_scheme: Arc::new(treemap::color::Scheme::from_config(&start.treemap_colors)),
            treemap_colors: start.treemap_colors,
            color_pickers: None,
            color_subscriptions: Vec::new(),
            drive_free: None,
            shortcuts: shortcuts::ShortcutsUi::new(start.shortcuts),
            tour: None,
            config_watch: None,
            tree_columns: TreeColumns::from_saved(
                &start.tree_column_widths,
                &start.tree_column_visibility,
            ),
        }
    }

    /// The tree the charts draw: the finished scan, or the newest live snapshot while walking.
    pub fn chart_tree(&self) -> Option<Arc<FileTree>> {
        self.tree.clone().or_else(|| self.live_tree.clone())
    }

    /// Tween access for this frame, present only while a walk's snapshots are on screen.
    pub fn live_tween(&self) -> Option<LiveTween<'_>> {
        (self.live_tree.is_some() && !self.reduced_motion).then(|| LiveTween {
            tweens: &self.chart_tweens,
            now: std::time::Instant::now(),
        })
    }

    pub fn refresh_tree_state(&mut self, cx: &mut Context<Self>) {
        self.rebuild_tree(cx);
    }

    /// Creates the search box once, and keeps `query` in step with what the user types.
    pub fn ensure_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_input.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search  ·  name  ext:rpf  size:>1gb  path:steam")
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |shell: &mut Shell, input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value();
                    shell.query = shell.requery(&text);
                    shell.refresh_tree_state(cx);
                    shell.sync_hash_search(cx);
                    cx.notify();
                }
                if matches!(event, InputEvent::PressEnter { .. }) {
                    shell.remember_search();
                }
            },
        );
        self.search_input = Some(input);
        self._search_sub = Some(sub);
    }

    fn clear_tree(&mut self) {
        self.export_note = None;
        self.end_live();
        self.dup.reset();
        self.scan_io.clear();
        self.tree = None;
        self.provenance = None;
        self.last_scan.shown = None;
        self.scan_root = None;
        self.query = Query::new(self.query.text(), None);
        self.tree_state = None;
        self.tree_sub = None;
        self.tree_expanded.clear();
        self.tree_restore_select = None;
        self.focus = NodeId::ROOT;
        self.clear_analyses();
        self.sunburst_hover = None;
    }

    fn install_tree(
        &mut self,
        files: FileTree,
        scan_root: PathBuf,
        provenance: ScanProvenance,
        cx: &mut Context<Self>,
    ) {
        let started = std::time::Instant::now();
        // Whatever replaces the tree, it is no longer the kept one.
        self.last_scan.shown = None;
        self.query = Query::new(self.query.text(), Some(&files));
        // A fresh tree starts with its top-level folders collapsed; a pending view may reopen
        // the folders the user had open before a rescan.
        self.tree_expanded.clear();
        self.tree_restore_select = None;
        self.focus = NodeId::ROOT;
        self.apply_pending_view(&files, &scan_root);
        self.tree_state = None;
        self.tree_sub = None;
        self.tree = Some(Arc::new(files));
        self.scan_root = Some(scan_root);
        self.rebuild_tree(cx);
        self.provenance = Some(provenance);
        self.focus = NodeId::ROOT;
        self.refresh_extensions(cx);
        self.refresh_dev_storage(cx);
        // Digests found for the last tree name its node ids, which mean nothing in this one.
        self.hash_search = Default::default();
        self.sync_hash_search(cx);
        self.nav.reset_for_tree();
        self.drive_free = self
            .scan_root
            .as_deref()
            .filter(|root| root.parent().is_none())
            .and_then(timberstat_engine::probe::disk_space)
            .map(|(_, free)| free);
        tracing::info!(
            "{}",
            timberstat_core::timing::line("install tree", started.elapsed())
        );
    }

    pub fn focus_on(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let from = self.focus;
        self.record_navigation(from, node);
        self.focus_without_history(node, cx);
    }

    /// Makes the charts show `node`: a folder opens, and a file is selected in its folder.
    pub(super) fn show_in_charts(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let Some(entry) = self.tree.as_deref().and_then(|files| files.node(node)) else {
            return;
        };
        let (folder, selected) = match entry.kind() {
            timberstat_filesystem::EntryKind::Directory => (node, None),
            _ => (entry.parent().unwrap_or(NodeId::ROOT), Some(node)),
        };
        if folder != self.focus {
            self.focus_on(folder, cx);
        }
        self.selected = selected;
        cx.notify();
    }

    /// Moves the focus without touching Back/Forward. Used by Back and Forward themselves.
    pub(super) fn focus_without_history(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.focus = node;
        self.refresh_extensions(cx);
        self.selected = None;
        self.menu = None;
        self.sunburst_hover = None;
        cx.notify();
    }

    /// Rings the sunburst draws now: the configured count moved by the zoom step.
    pub fn rings_now(&self) -> u32 {
        clamp_view_depth(stepped(self.rings_base, self.zoom))
    }

    /// Levels of folders the treemap nests now: the configured depth moved by the zoom step.
    pub fn depth_now(&self) -> u32 {
        clamp_view_depth(stepped(self.depth_base, self.zoom))
    }

    /// Moves the detail level by `step`, never past `ZOOM_STEPS` either way.
    /// `0`: back to the configured detail.
    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        if self.zoom != 0 {
            self.zoom = 0;
            self.sunburst_hover = None;
            cx.notify();
        }
    }

    pub fn zoom_by(&mut self, step: i32, cx: &mut Context<Self>) {
        let next = (self.zoom + step).clamp(-ZOOM_STEPS, ZOOM_STEPS);
        if next != self.zoom {
            self.zoom = next;
            self.sunburst_hover = None;
            cx.notify();
        }
    }

    /// Rebuilds every view from the tree already in memory. Nothing is scanned: the focus
    /// returns to the root if its folder is gone, the search re-runs, and the Files tree and
    /// extension totals are rebuilt.
    pub fn refresh_view(&mut self, cx: &mut Context<Self>) {
        let Some(files) = self.tree.clone() else {
            return;
        };
        if files.node(self.focus).is_none() {
            self.focus = NodeId::ROOT;
        }
        self.selected = self.selected.filter(|node| files.node(*node).is_some());
        let text = self.query.text().to_string();
        self.query = Query::new(&text, Some(files.as_ref()));
        self.refresh_tree_state(cx);
        self.refresh_extensions(cx);
        self.sunburst_hover = None;
        self.view_note = Some("views refreshed from the scan in memory".to_string());
        cx.notify();
    }

    pub fn sunburst_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let files = self.chart_tree();
        let hover = match (self.sunburst_bounds.get(), files.as_deref()) {
            (Some(bounds), Some(files)) => {
                let levels = self.rings_now();
                let arcs = rings::sunburst_arcs(files, self.focus, self.basis, levels);
                rings::sunburst_hit(&arcs, bounds, position, levels)
                    .map(|node| (node, position - bounds.origin))
            }
            _ => None,
        };
        if hover != self.sunburst_hover {
            self.sunburst_hover = hover;
            cx.notify();
        }
    }

    pub fn sunburst_leave(&mut self, cx: &mut Context<Self>) {
        if self.sunburst_hover.take().is_some() {
            cx.notify();
        }
    }

    pub fn focus_up(&mut self, cx: &mut Context<Self>) {
        let parent = self
            .chart_tree()
            .and_then(|files| files.node(self.focus).and_then(|node| node.parent()));
        if let Some(parent) = parent {
            self.focus = parent;
            self.refresh_extensions(cx);
            self.sunburst_hover = None;
            cx.notify();
        }
    }
}
