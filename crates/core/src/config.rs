use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use crate::relayout::RelayoutMode;
use crate::scan_mode::ScanModeChoice;
use config::{Config, Environment, File, FileFormat};
use serde::{Deserialize, Serialize};

use crate::error::ConfigError;
use crate::view_depth::{DEFAULT_VIEW_DEPTH, clamp_view_depth};
use crate::workspace::WorkspaceLayout;

/// Smallest and largest UI scale a config file may ask for. Values outside are clamped.
pub const UI_SCALE_MIN: f32 = 0.6;
pub const UI_SCALE_MAX: f32 = 1.5;
/// Starting point: smaller than GPUI's 16px rem, since the default text read too large.
pub const DEFAULT_UI_SCALE: f32 = 0.85;
/// Starting widths of the Files tree columns: name, percent, size, on-disk, items, modified (px).
pub const DEFAULT_TREE_COLUMN_WIDTHS: [f32; 6] = [60.0, 72.0, 72.0, 56.0, 118.0, 56.0];
/// Whether each Files tree column starts shown. All six start shown.
pub const DEFAULT_TREE_COLUMN_VISIBILITY: [bool; 6] = [true; 6];

/// Clamps a UI scale to the supported range. A non-finite value falls back to the default.
pub fn clamp_ui_scale(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(UI_SCALE_MIN, UI_SCALE_MAX)
    } else {
        DEFAULT_UI_SCALE
    }
}

/// The only configuration schema this build reads or writes.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// File name inside the platform configuration directory.
pub const CONFIG_FILE_NAME: &str = "config.json";

/// The product name. It names the per-user config, data and log folders.
pub const APP_NAME: &str = "TimberStat";
/// The name before the rename. Its config is copied over once (see [`adopt_legacy_config`]).
const LEGACY_APP_NAME: &str = "HmstdDirStat";

/// Environment variable prefix. `HMSTD_THEME=dark` overrides the file for one run.
pub const ENV_PREFIX: &str = "HMSTD";

/// Theme preference persisted across runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    /// Follow the operating system appearance.
    #[default]
    System,
    Light,
    Dark,
    /// Dark surfaces with white text, solid borders and a bright focus ring.
    HighContrast,
}

/// Versioned application configuration.
///
/// Unknown fields are ignored so that a newer file written by a future build
/// within the same schema version does not break an older one.
//
//@ ADR: archive-preferred-handler-config
// Decision: introduce `archive.preferred_handler` under `config.json`
// (section `archive`) with value = handler family id string ("sevenzip",
// "tar", ...). Scope is per-user (each user gets their own config file).
// UI calls `ArchiveManager::with_preferred(config.archive.preferred_handler)`.
// Missing preferred handler → hard error (`PreferredHandlerMissing`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub schema_version: u32,
    #[serde(default)]
    pub theme: ThemePreference,
    /// Scales text and rem-based spacing. Set in config.json or with `HMSTD_UI_SCALE`.
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    /// The widget layout last saved. `None` until the user changes it.
    #[serde(default)]
    pub workspace: Option<WorkspaceLayout>,
    /// Preference stored in `config.json` under `archive.preferred_handler`.
    ///
    /// Values are `HandlerFamily::id()` strings ("sevenzip", "tar", "unzip", ...).
    /// `None` means automatic handler selection (7-Zip, then tar, then unzip, ...).
    ///
    /// Scope is per-user (the config file is per-user); there is no per-profile layer.
    /// UI code calls `ArchiveManager::with_preferred(config.archive.preferred_handler)`
    /// to apply it; a missing preferred handler is a hard error (`PreferredHandlerMissing`).
    #[serde(default)]
    pub preferred_handler: Option<String>,
    /// Per-drive scan mode, keyed by drive letter (`C`). Drives without an entry use `Auto`.
    #[serde(default)]
    pub drive_modes: std::collections::BTreeMap<String, crate::scan_mode::ScanModeChoice>,
    /// Rings the sunburst draws. Set in config.json or with `HMSTD_SUNBURST_RINGS`.
    #[serde(default = "default_view_depth")]
    pub sunburst_rings: u32,
    /// Levels of folders the treemap nests. Set in config.json or with `HMSTD_TREEMAP_DEPTH`.
    #[serde(default = "default_view_depth")]
    pub treemap_depth: u32,
    /// How often the live charts relayout during a walk. Set in config.json or with
    /// `HMSTD_RELAYOUT` (`per_folder` or `per_snapshot`).
    #[serde(default)]
    pub relayout: RelayoutMode,
    /// File types every walk leaves out, without the dot (`iso`, `tmp`). Empty by default.
    #[serde(default)]
    pub exclude_extensions: Vec<String>,
    /// Folders every walk leaves out, with everything beneath them. Empty by default.
    #[serde(default)]
    pub exclude_paths: Vec<PathBuf>,
    /// Folder names every walk leaves out wherever they appear. Empty by default.
    #[serde(default)]
    pub exclude_folder_names: Vec<String>,
    /// Directory-listing worker threads. `0` chooses a default from the CPU count.
    #[serde(default)]
    pub scan_threads: u32,
    /// Leave out hidden and system entries (Windows attributes; dot-names on Unix).
    #[serde(default)]
    pub scan_skip_hidden: bool,
    /// Count each hard-linked file once. Off counts every link and skips the identity set.
    #[serde(default = "default_true")]
    pub scan_track_hardlinks: bool,
    /// Leave out common Windows system/junk folders: $Recycle.Bin, $WinREAgent, Config.Msi,
    /// PerfLogs and MSOCache.
    #[serde(default = "default_true")]
    pub scan_skip_common_folders: bool,
    /// Keep the last Fast scan of each drive, reopen it at launch and let the next Fast scan
    /// read only what changed. Turning it off deletes the kept scans.
    #[serde(default = "default_true")]
    pub keep_last_scan: bool,
    /// Widths of the six columns of the Files tree row (in px). Set in config.json or with
    /// `HMSTD_TREE_COLUMN_WIDTHS`. Defaults to `[60., 72., 72., 56., 118., 56.]`.
    #[serde(default = "default_tree_column_widths")]
    pub tree_column_widths: Vec<f32>,
    /// Which of the six Files tree columns are shown. The name column is always shown.
    #[serde(default = "default_tree_column_visibility")]
    pub tree_column_visibility: Vec<bool>,
    /// Accent color as `#RRGGBB`, used for focus rings, selection and links. `None` keeps the
    /// theme's own accent. A value that is not a six-digit hex color is ignored.
    #[serde(default)]
    pub accent_color: Option<String>,
    /// The theme family the picker selected, such as `ghibli` or `catppuccin-mocha`. `None`
    /// keeps the application's own look.
    #[serde(default)]
    pub theme_family: Option<String>,
    /// A Catppuccin accent, such as `mauve`. Only Catppuccin flavours use it.
    #[serde(default)]
    pub theme_accent: Option<String>,
    /// A primary-color preset for the shadcn families, such as `teal`.
    #[serde(default)]
    pub theme_primary: Option<String>,
    /// Corner radius in pixels, from 0 to 32. `None` keeps the theme's own radius.
    #[serde(default)]
    pub theme_radius: Option<u8>,
    /// Keyboard shortcuts by command id, such as `"find_files": "ctrl-f"`. An id listed here
    /// replaces its default key; an empty string removes the key. See the app's keymap.
    #[serde(default)]
    pub shortcuts: std::collections::BTreeMap<String, String>,
    /// Searches the user saved, in the order they were saved.
    #[serde(default)]
    pub saved_searches: Vec<SavedSearch>,
    /// Recent searches, newest first, at most [`SEARCH_HISTORY_MAX`].
    #[serde(default)]
    pub search_history: Vec<String>,
    /// Folders the user bookmarked, shown under Places.
    #[serde(default)]
    pub bookmarks: Vec<PathBuf>,
    /// Folders scanned recently, newest first.
    #[serde(default)]
    pub recent_locations: Vec<PathBuf>,
    /// Live charts jump to each new layout instead of animating. Also `HMSTD_REDUCED_MOTION`.
    #[serde(default)]
    pub reduced_motion: bool,
    /// Writes detailed debug logs: slow folder listings, live snapshot costs and a walk
    /// timing breakdown. Toggled in Settings under Diagnostics.
    #[serde(default)]
    pub debug_logging: bool,
    /// What the treemap's colors mean. Also `HMSTD_COLOR_MODE`.
    #[serde(default)]
    pub color_mode: ColorMode,
    /// The treemap's color palette and per-kind overrides.
    #[serde(default)]
    pub treemap_colors: TreemapColors,
    /// Where the treemap's color key is drawn.
    #[serde(default)]
    pub treemap_legend: LegendPosition,
    /// The corner of the delete progress and result card.
    #[serde(default)]
    pub delete_card_corner: CardCorner,
    /// The first-run tour was shown, or this file is older than the tour. A file without the key
    /// counts as seen, so only a new user, who has no file yet, gets the tour.
    #[serde(default = "seen")]
    pub tour_seen: bool,
}

fn seen() -> bool {
    true
}

/// The colors the treemap draws with, as the user chose them in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TreemapColors {
    /// A preset name (`spectrum`, `colorblind`, `muted`, `warm`) or `custom`. `None` is the
    /// spectrum. Also `HMSTD_TREEMAP_PALETTE` for one run.
    #[serde(default)]
    pub palette: Option<String>,
    /// Folder swatches as `#RRGGBB`, drawn in order. Used when `palette` is `custom`.
    #[serde(default)]
    pub custom: Vec<String>,
    /// Kind colors by kind id (`cache`, `images`), as `#RRGGBB`. A kind not listed keeps its
    /// default color.
    #[serde(default)]
    pub kinds: std::collections::BTreeMap<String, String>,
}

/// Normalizes `#RRGGBB` (the `#` optional, either case) to lowercase `#rrggbb`. `None` when the
/// text is not a six-digit hex color.
pub fn normalize_hex(text: &str) -> Option<String> {
    parse_hex_color(text).map(|(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"))
}

impl TreemapColors {
    /// Sets one kind's color from typed text. Empty text removes the override. Text that is not
    /// a hex color is refused, and the colors stay as they were. Returns whether they changed.
    pub fn set_kind_from_text(&mut self, id: &str, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return self.kinds.remove(id).is_some();
        }
        match normalize_hex(text) {
            Some(hex) => {
                let changed = self.kinds.get(id) != Some(&hex);
                self.kinds.insert(id.to_owned(), hex);
                changed
            }
            None => false,
        }
    }

    /// Sets the folder swatches from a comma-separated list of hex colors. A list that is valid
    /// and not empty also switches the palette to `custom`. Returns `false`, and changes nothing,
    /// when any entry is not a hex color.
    pub fn set_swatches_from_text(&mut self, text: &str) -> bool {
        let entries: Vec<&str> = text
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .collect();
        let mut swatches = Vec::with_capacity(entries.len());
        for entry in entries {
            match normalize_hex(entry) {
                Some(hex) => swatches.push(hex),
                None => return false,
            }
        }
        self.custom = swatches;
        if !self.custom.is_empty() {
            self.palette = Some("custom".to_owned());
        }
        true
    }

    /// The folder swatches as they are typed back into the field: `#rrggbb, #rrggbb`.
    pub fn swatches_text(&self) -> String {
        self.custom.join(", ")
    }
}

/// What the treemap's colors mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// By kind of data: code, caches, build output, media, documents... (the default).
    #[default]
    Kind,
    /// By how long ago files last changed.
    Age,
    /// Each top folder its own color, files by extension.
    Folder,
}

impl ColorMode {
    pub const ALL: [ColorMode; 3] = [ColorMode::Kind, ColorMode::Age, ColorMode::Folder];

    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Kind => "Kind of data",
            ColorMode::Age => "Age",
            ColorMode::Folder => "Folder and extension",
        }
    }

    /// The next mode, for the cycle key.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

/// Where the treemap's color key is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegendPosition {
    /// In its own strip under the map (the default).
    #[default]
    Footer,
    /// In its own strip between the path and the map.
    Header,
    /// Over the bottom-left corner of the map.
    Floating,
    /// Not drawn.
    Hidden,
}

impl LegendPosition {
    pub const ALL: [LegendPosition; 4] = [
        LegendPosition::Footer,
        LegendPosition::Header,
        LegendPosition::Floating,
        LegendPosition::Hidden,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LegendPosition::Footer => "Footer",
            LegendPosition::Header => "Header",
            LegendPosition::Floating => "Floating over the map",
            LegendPosition::Hidden => "Hidden",
        }
    }

    /// The next position, for the cycle key.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

/// The window corner the delete progress and result card sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardCorner {
    #[default]
    BottomRight,
    BottomLeft,
    TopLeft,
    TopRight,
}

impl CardCorner {
    /// Clockwise from the default, the order the Move button follows.
    pub const ALL: [CardCorner; 4] = [
        CardCorner::BottomRight,
        CardCorner::BottomLeft,
        CardCorner::TopLeft,
        CardCorner::TopRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CardCorner::BottomRight => "Bottom right",
            CardCorner::BottomLeft => "Bottom left",
            CardCorner::TopLeft => "Top left",
            CardCorner::TopRight => "Top right",
        }
    }

    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

/// Recent searches kept in `search_history`.
pub const SEARCH_HISTORY_MAX: usize = 20;

/// A query saved under a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSearch {
    pub name: String,
    pub query: String,
}

/// Puts `query` at the front of `history`, without repeats, keeping at most
/// [`SEARCH_HISTORY_MAX`]. Blank queries are not recorded.
pub fn push_history(history: &mut Vec<String>, query: &str) {
    let query = query.trim();
    if query.is_empty() {
        return;
    }
    history.retain(|old| old != query);
    history.insert(0, query.to_owned());
    history.truncate(SEARCH_HISTORY_MAX);
}

impl AppConfig {
    /// The accent color as RGB, when `accent_color` holds a valid `#RRGGBB` value.
    pub fn accent_rgb(&self) -> Option<(u8, u8, u8)> {
        self.accent_color.as_deref().and_then(parse_hex_color)
    }
}

/// Parses `#RRGGBB` (the `#` is optional, letters may be either case). Anything else is `None`.
pub fn parse_hex_color(text: &str) -> Option<(u8, u8, u8)> {
    let digits = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&digits[range], 16).ok();
    Some((channel(0..2)?, channel(2..4)?, channel(4..6)?))
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            theme: ThemePreference::default(),
            ui_scale: DEFAULT_UI_SCALE,
            workspace: None,
            preferred_handler: None,
            drive_modes: Default::default(),
            sunburst_rings: DEFAULT_VIEW_DEPTH,
            treemap_depth: DEFAULT_VIEW_DEPTH,
            relayout: RelayoutMode::default(),
            exclude_extensions: Vec::new(),
            exclude_paths: Vec::new(),
            exclude_folder_names: Vec::new(),
            scan_threads: 0,
            scan_skip_hidden: false,
            scan_track_hardlinks: true,
            scan_skip_common_folders: true,
            tree_column_widths: default_tree_column_widths(),
            tree_column_visibility: default_tree_column_visibility(),
            accent_color: None,
            theme_family: None,
            theme_accent: None,
            theme_primary: None,
            theme_radius: None,
            shortcuts: Default::default(),
            saved_searches: Vec::new(),
            search_history: Vec::new(),
            bookmarks: Vec::new(),
            recent_locations: Vec::new(),
            reduced_motion: false,
            debug_logging: false,
            color_mode: ColorMode::Kind,
            treemap_colors: TreemapColors::default(),
            treemap_legend: LegendPosition::Footer,
            delete_card_corner: CardCorner::BottomRight,
            tour_seen: false,
            keep_last_scan: true,
        }
    }
}

/// Resolves the default configuration file path for this user. In portable mode (see
/// [`crate::paths`]) it is `config.json` inside the portable data folder beside the exe.
pub fn default_config_path() -> Result<PathBuf, ConfigError> {
    if let Some(root) = crate::paths::portable_root() {
        return Ok(root.join(CONFIG_FILE_NAME));
    }
    let dirs =
        directories::ProjectDirs::from("", "", APP_NAME).ok_or(ConfigError::NoConfigDirectory)?;
    Ok(dirs.config_dir().join(CONFIG_FILE_NAME))
}

/// Folder for saved scans. It sits under the local data folder, not the roaming config
/// folder, because one scan can be large and should not sync between machines.
pub fn default_scans_dir() -> Result<PathBuf, ConfigError> {
    if let Some(root) = crate::paths::portable_root() {
        return Ok(root.join("scans"));
    }
    let dirs =
        directories::ProjectDirs::from("", "", APP_NAME).ok_or(ConfigError::NoConfigDirectory)?;
    Ok(dirs.data_local_dir().join("scans"))
}

/// Where the config lived before the rename, if this platform has a config folder.
pub fn legacy_config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", LEGACY_APP_NAME)
        .map(|dirs| dirs.config_dir().join(CONFIG_FILE_NAME))
}

/// Copies the pre-rename config to `new` when `new` does not exist yet, so the saved layout,
/// theme and UI scale survive the rename. The old file is only read, never changed or
/// removed. Returns true when a copy was made.
pub fn adopt_legacy_config(legacy: &Path, new: &Path) -> std::io::Result<bool> {
    if new.exists() || !legacy.is_file() {
        return Ok(false);
    }
    if let Some(parent) = new.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(legacy, new)?;
    Ok(true)
}

/// Builds the environment layer from an explicit variable map.
///
/// Keys are `HMSTD_<FIELD>`; nested fields would use `__` as separator.
fn env_source(vars: std::collections::HashMap<String, String>) -> Environment {
    Environment::with_prefix(ENV_PREFIX)
        // config-rs otherwise reuses `separator` as the prefix separator,
        // which would expect `HMSTD__THEME` instead of `HMSTD_THEME`.
        .prefix_separator("_")
        .separator("__")
        .source(Some(vars))
}

/// Layers defaults, an optional JSON file, and optional environment overrides
/// with config-rs, then validates the schema version.
fn layered_load(path: &Path, env: Option<Environment>) -> Result<AppConfig, ConfigError> {
    let mut builder = Config::builder()
        .set_default("schema_version", i64::from(CURRENT_SCHEMA_VERSION))?
        .set_default("theme", "system")?
        .set_default("ui_scale", f64::from(DEFAULT_UI_SCALE))?
        .set_default("sunburst_rings", i64::from(DEFAULT_VIEW_DEPTH))?
        .set_default("treemap_depth", i64::from(DEFAULT_VIEW_DEPTH))?
        .set_default("relayout", RelayoutMode::default().as_str())?
        .set_default("tour_seen", path.exists())?
        .add_source(File::from(path).format(FileFormat::Json).required(false));
    if let Some(env) = env {
        builder = builder.add_source(env);
    }
    let config: AppConfig = builder.build()?.try_deserialize()?;

    if config.schema_version != CURRENT_SCHEMA_VERSION {
        return Err(ConfigError::UnsupportedVersion {
            found: config.schema_version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    Ok(config)
}

/// Loads the effective configuration: defaults, then `path` if present, then
/// `HMSTD_*` environment variables.
///
/// A missing file is not an error. A present file that fails to parse, has a
/// wrong value type, or has an unsupported version is rejected; it is never
/// rewritten by a read.
pub fn load_from(path: &Path) -> Result<AppConfig, ConfigError> {
    layered_load(path, Some(env_source(std::env::vars().collect())))
}

/// Saves configuration to `path` atomically.
///
/// The document is written to a sibling temporary file, flushed to disk, and
/// then renamed over the target. If a step before the rename fails, the
/// previous file is left intact.
pub fn save_to(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    let io_err = |source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    };

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }

    let mut json =
        serde_json::to_string_pretty(config).map_err(|source| ConfigError::Serialize { source })?;
    json.push('\n');

    let tmp = path.with_extension("json.tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();

    if let Err(source) = result {
        let _ = fs::remove_file(&tmp);
        return Err(io_err(source));
    }
    Ok(())
}

/// Persists the widget layout. Reads the file without environment overrides, replaces only the
/// workspace entry, and saves.
pub fn store_workspace_layout(path: &Path, layout: &WorkspaceLayout) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.workspace = Some(layout.clone());
    save_to(path, &config)
}

/// Persists a theme choice. Reads the file without environment overrides,
/// replaces only the theme, and saves, so a one-run override is never written.
/// Saves the UI scale, clamped to the supported range.
pub fn store_ui_scale(path: &Path, scale: f32) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.ui_scale = clamp_ui_scale(scale);
    save_to(path, &config)
}

/// Saves the custom accent color. `None` restores the theme's own accent.
pub fn store_accent_color(path: &Path, accent: Option<(u8, u8, u8)>) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.accent_color = accent.map(|(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"));
    save_to(path, &config)
}

/// Saves the sunburst ring count and treemap depth, clamped to the supported range.
pub fn store_view_depths(
    path: &Path,
    sunburst_rings: u32,
    treemap_depth: u32,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.sunburst_rings = clamp_view_depth(sunburst_rings);
    config.treemap_depth = clamp_view_depth(treemap_depth);
    save_to(path, &config)
}

/// Saves one drive's scan mode. `drive` is its letter, such as `C`.
pub fn store_drive_mode(
    path: &Path,
    drive: char,
    choice: ScanModeChoice,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config
        .drive_modes
        .insert(drive.to_ascii_uppercase().to_string(), choice);
    save_to(path, &config)
}

/// Saves the live-chart relayout mode. Reads the file without environment overrides, so a
/// one-run `HMSTD_RELAYOUT` is never written.
pub fn store_relayout(path: &Path, mode: RelayoutMode) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.relayout = mode;
    save_to(path, &config)
}

/// Saves the scan exclusions: file types (without the dot) and folders.
pub fn store_exclusions(
    path: &Path,
    extensions: Vec<String>,
    folders: Vec<PathBuf>,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.exclude_extensions = extensions;
    config.exclude_paths = folders;
    save_to(path, &config)
}

/// Saves the scanner tuning: folder names left out, worker threads, hidden/system skip and
/// hard-link counting.
pub fn store_scan_tuning(
    path: &Path,
    folder_names: Vec<String>,
    threads: u32,
    skip_hidden: bool,
    track_hardlinks: bool,
    skip_common_folders: bool,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.exclude_folder_names = folder_names;
    config.scan_threads = threads;
    config.scan_skip_hidden = skip_hidden;
    config.scan_track_hardlinks = track_hardlinks;
    config.scan_skip_common_folders = skip_common_folders;
    save_to(path, &config)
}

/// Saves the Files tree column widths. Reads the file without environment overrides, replaces
/// only the widths, and saves, so a one-run resize is not persisted.
pub fn store_tree_column_widths(path: &Path, widths: &[f32]) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.tree_column_widths = widths.to_vec();
    save_to(path, &config)
}

/// Saves which Files tree columns are shown. Reads the file without environment overrides,
/// replaces only the visibility, and saves, so a one-run setting is not persisted.
pub fn store_tree_column_visibility(path: &Path, visibility: &[bool]) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.tree_column_visibility = visibility.to_vec();
    save_to(path, &config)
}

/// Saves the saved searches and the recent-search history.
pub fn store_searches(
    path: &Path,
    saved: Vec<SavedSearch>,
    history: Vec<String>,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.saved_searches = saved;
    config.search_history = history;
    save_to(path, &config)
}

/// Saves the bookmarks and the recent scan locations.
pub fn store_places(
    path: &Path,
    bookmarks: Vec<PathBuf>,
    recent: Vec<PathBuf>,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.bookmarks = bookmarks;
    config.recent_locations = recent;
    save_to(path, &config)
}

/// Saves the keyboard shortcut overrides (`id` → keys; an empty value removes the key).
pub fn store_shortcuts(
    path: &Path,
    shortcuts: std::collections::BTreeMap<String, String>,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.shortcuts = shortcuts;
    save_to(path, &config)
}

pub fn store_color_mode(path: &Path, mode: ColorMode) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.color_mode = mode;
    save_to(path, &config)
}

/// Saves where the treemap's color key is drawn.
pub fn store_treemap_legend(path: &Path, position: LegendPosition) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.treemap_legend = position;
    save_to(path, &config)
}

/// Saves the corner of the delete card.
pub fn store_delete_card_corner(path: &Path, corner: CardCorner) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.delete_card_corner = corner;
    save_to(path, &config)
}

/// Saves the treemap palette and color overrides. Reads the file without environment overrides.
pub fn store_treemap_colors(path: &Path, colors: TreemapColors) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.treemap_colors = colors;
    save_to(path, &config)
}

/// Records that the first-run tour was shown, so it does not open by itself again.
pub fn store_tour_seen(path: &Path) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.tour_seen = true;
    save_to(path, &config)
}

pub fn store_reduced_motion(path: &Path, reduced: bool) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.reduced_motion = reduced;
    save_to(path, &config)
}

/// Saves whether the last Fast scan is kept.
pub fn store_keep_last_scan(path: &Path, keep: bool) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.keep_last_scan = keep;
    save_to(path, &config)
}

/// Saves the detailed debug-logging toggle.
pub fn store_debug_logging(path: &Path, enabled: bool) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.debug_logging = enabled;
    save_to(path, &config)
}

pub fn store_theme_preference(path: &Path, theme: ThemePreference) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    config.theme = theme;
    save_to(path, &config)
}

/// Saves the theme picker's selection. Reads the file without environment overrides, replaces
/// only the theme entries, and saves, so a one-run override is never written.
pub fn store_theme_selection(
    path: &Path,
    selection: &crate::theme_selection::ThemeSelection,
) -> Result<(), ConfigError> {
    let mut config = layered_load(path, None)?;
    selection.write_config(&mut config);
    save_to(path, &config)
}

#[cfg(test)]
#[path = "config_a11y_tests.rs"]
mod a11y_tests;
#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;

fn default_ui_scale() -> f32 {
    DEFAULT_UI_SCALE
}

fn default_tree_column_widths() -> Vec<f32> {
    DEFAULT_TREE_COLUMN_WIDTHS.to_vec()
}

fn default_tree_column_visibility() -> Vec<bool> {
    DEFAULT_TREE_COLUMN_VISIBILITY.to_vec()
}

fn default_view_depth() -> u32 {
    DEFAULT_VIEW_DEPTH
}

#[cfg(test)]
mod view_depth_tests {
    use super::*;

    #[test]
    fn config_without_depth_keys_uses_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"schema_version":1}"#).unwrap();
        let config = layered_load(&path, None).unwrap();
        assert_eq!(config.sunburst_rings, DEFAULT_VIEW_DEPTH);
        assert_eq!(config.treemap_depth, DEFAULT_VIEW_DEPTH);
    }

    #[test]
    fn environment_sets_sunburst_rings_for_the_run_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"schema_version":1,"sunburst_rings":2}"#).unwrap();
        let mut vars = std::collections::HashMap::new();
        vars.insert("HMSTD_SUNBURST_RINGS".to_string(), "5".to_string());
        let config = layered_load(&path, Some(env_source(vars))).unwrap();
        assert_eq!(config.sunburst_rings, 5);
        assert_eq!(layered_load(&path, None).unwrap().sunburst_rings, 2);
    }
}

#[cfg(test)]
mod ui_scale_tests {
    use super::*;

    #[test]
    fn ui_scale_is_clamped_and_non_finite_falls_back() {
        assert_eq!(clamp_ui_scale(1.0), 1.0);
        assert_eq!(clamp_ui_scale(0.1), UI_SCALE_MIN);
        assert_eq!(clamp_ui_scale(9.0), UI_SCALE_MAX);
        assert_eq!(clamp_ui_scale(f32::NAN), DEFAULT_UI_SCALE);
    }

    #[test]
    fn missing_ui_scale_uses_the_default() {
        let config: AppConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
        assert_eq!(config.ui_scale, DEFAULT_UI_SCALE);
    }
}
