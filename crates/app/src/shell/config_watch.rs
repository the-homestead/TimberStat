//! Reloads config.json while the app runs. The file is checked every two seconds; when its
//! modification time or size changes, it is read again and every setting that can change in
//! place is applied: theme and accent, UI scale, scan exclusions, chart depths, live-chart
//! relayout, reduced motion, debug logging, saved searches, bookmarks and recent folders.
//!
//! Keyboard shortcuts apply on the next start: GPUI can only drop every binding at once, and
//! that would also drop the text-editing keys the input fields need.
//!
//! The app's own saves change the file too; reading back what was just written changes nothing.
//! A file that does not parse is logged and ignored, and the running settings stay.

use std::{path::PathBuf, time::Duration};

use gpui_kit::*;
use timberstat_core::config::{self, AppConfig};

use timberstat_core::view_depth::clamp_view_depth;

use super::Shell;

const POLL: Duration = Duration::from_secs(2);

/// What identifies one version of the file without reading it.
fn stamp(path: &std::path::Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Shell {
    /// Starts the watcher. Called once, when the window's shell is created.
    pub fn watch_config(&mut self, cx: &mut Context<Self>) {
        let Ok(path) = config::default_config_path() else {
            return;
        };
        self.config_watch = Some(cx.spawn(async move |this, cx| {
            let mut last = stamp(&path);
            loop {
                cx.background_executor().timer(POLL).await;
                let now = stamp(&path);
                if now == last {
                    continue;
                }
                last = now;
                let read_path: PathBuf = path.clone();
                let loaded = cx
                    .background_executor()
                    .spawn(async move { config::load_from(&read_path) })
                    .await;
                let alive = this
                    .update(cx, |shell, cx| match loaded {
                        Ok(config) => shell.apply_reloaded_config(config, cx),
                        Err(error) => tracing::warn!(
                            %error,
                            "config.json changed but does not parse; keeping the running settings"
                        ),
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));
    }

    fn apply_reloaded_config(&mut self, config: AppConfig, cx: &mut Context<Self>) {
        tracing::info!("config.json changed on disk; applying it");
        let selection = timberstat_core::theme_selection::ThemeSelection::from_config(&config);
        crate::theme::apply_theme(config.theme, &selection, config.accent_rgb(), cx);
        self.ui_scale = config::clamp_ui_scale(config.ui_scale);
        self.exclude_extensions = config.exclude_extensions;
        self.exclude_paths = config.exclude_paths;
        self.exclude_folder_names = config.exclude_folder_names;
        self.scan_threads = config.scan_threads;
        self.skip_hidden = config.scan_skip_hidden;
        self.track_hardlinks = config.scan_track_hardlinks;
        self.skip_common_folders = config.scan_skip_common_folders;
        self.relayout = config.relayout;
        self.rings_base = clamp_view_depth(config.sunburst_rings);
        self.depth_base = clamp_view_depth(config.treemap_depth);
        self.set_reduced_motion_in_memory(config.reduced_motion);
        self.set_debug_logging_in_memory(config.debug_logging);
        self.set_keep_last_scan_in_memory(config.keep_last_scan, cx);
        self.color_mode = config.color_mode;
        self.treemap_legend = config.treemap_legend;
        self.delete_card_corner = config.delete_card_corner;
        self.set_treemap_colors_in_memory(config.treemap_colors);
        self.shortcuts.overrides = config.shortcuts;
        self.searches.saved = config.saved_searches;
        self.searches.history = config.search_history;
        self.nav.bookmarks = config.bookmarks;
        self.nav.recent = config.recent_locations;
        cx.notify();
    }
}
