#![cfg_attr(windows, windows_subsystem = "windows")]
//! Application entry point: logging, configuration, volumes, then the window.

mod a11y;
mod args;
mod assets;
mod compare_model;
mod copy_text;
mod explore;
mod extensions;
mod history;
mod insights;
mod kinds;
mod layout;
mod open;
mod packing;
mod partition;
mod platform;
mod scan;
mod search;
mod shell;
mod theme;
mod tiles;
mod tree_model;
mod updater;

use anyhow::{Context as _, Result};
use gpui_kit::component::TitleBar;
use gpui_kit::*;
use timberstat_core::config::{self, AppConfig};

use shell::Shell;
use theme::apply_theme;

actions!(timberstat, [OpenCommandPalette]);

fn main() -> Result<()> {
    // Elevated Fast-scan helper: read the file table, write the result, exit. No window.
    let args: Vec<String> = std::env::args_os()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    if args.get(1).map(String::as_str) == Some("--fast-service") {
        std::process::exit(timberstat_engine::fast::service_main(&args[2..]));
    }
    // Elevated registry helper started by the uninstall dialog: delete the listed keys, write
    // the result file, exit. No window.
    if args.get(1).map(String::as_str) == Some(timberstat_uninstall::REGISTRY_HELPER_FLAG) {
        std::process::exit(timberstat_uninstall::registry_helper_main(&args[2..]));
    }
    // Run by the uninstallers before they delete the program: take the Explorer command off if it
    // opens this copy, and exit. No window.
    if args.get(1).map(String::as_str) == Some("--remove-explorer-menu") {
        std::process::exit(shell::remove_explorer_menu_main());
    }
    // `timberstat <folder>`, as the Explorer right-click command starts it.
    let start_folder = args::start_folder(std::env::args_os().skip(1));

    // The window has no console, so the log file is the record of what happened.
    let log_dir = timberstat_core::logging::log_dir()
        .unwrap_or_else(|| std::env::temp_dir().join("TimberStat-logs"));
    let log_file = timberstat_core::logging::init(&log_dir)
        .map_err(|error| anyhow::anyhow!("starting the log file: {error}"))?;
    tracing::info!(path = %log_file.display(), "log file");

    let config_path = config::default_config_path().context("resolving configuration path")?;
    // The app was renamed from HmstdDirStat. Its saved settings are copied over once.
    if let Some(legacy) = config::legacy_config_path() {
        match config::adopt_legacy_config(&legacy, &config_path) {
            Ok(true) => {
                tracing::info!(from = %legacy.display(), "settings copied from HmstdDirStat")
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "could not copy the HmstdDirStat settings"),
        }
    }
    let mut config_rejected = false;
    let app_config = match config::load_from(&config_path) {
        Ok(loaded) => loaded,
        Err(error) => {
            // The file is left untouched; the run continues with defaults.
            tracing::error!(%error, path = %config_path.display(), "configuration rejected, using defaults for this run");
            // Defaults say the tour is due, but someone with a config file is not a new user.
            // Keep nothing either: this file may be the one that turned keeping off.
            config_rejected = true;
            AppConfig {
                tour_seen: true,
                keep_last_scan: false,
                ..AppConfig::default()
            }
        }
    };
    if !timberstat_core::logging::env_overrides() {
        timberstat_core::logging::set_debug(app_config.debug_logging);
    }
    tracing::info!(path = %config_path.display(), theme = ?app_config.theme, "starting TimberStat");
    let layout = app_config.workspace.clone().unwrap_or_default();

    let volumes = timberstat_engine::volumes().unwrap_or_else(|error| {
        tracing::error!(%error, "could not list volumes");
        Vec::new()
    });

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            // Must run before any GPUI Kit component is used.
            gpui_kit::init(cx);
            cx.bind_keys(shell::keymap::bindings(&app_config.shortcuts, cx));
            let selection =
                timberstat_core::theme_selection::ThemeSelection::from_config(&app_config);
            apply_theme(app_config.theme, &selection, app_config.accent_rgb(), cx);
            theme::log_mode_changes(cx);
            let ui_scale = app_config.ui_scale;
            let drive_modes = app_config.drive_modes.clone();
            let scan = shell::ScanSettings {
                exclude_extensions: app_config.exclude_extensions.clone(),
                exclude_paths: app_config.exclude_paths.clone(),
                exclude_folder_names: app_config.exclude_folder_names.clone(),
                scan_threads: app_config.scan_threads,
                skip_hidden: app_config.scan_skip_hidden,
                track_hardlinks: app_config.scan_track_hardlinks,
                skip_common_folders: app_config.scan_skip_common_folders,
            };
            let charts = shell::ChartConfig {
                sunburst_rings: app_config.sunburst_rings,
                treemap_depth: app_config.treemap_depth,
                relayout: app_config.relayout,
            };

            if let Err(error) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1400.), px(900.)),
                        cx,
                    ))),
                    ..TitleBar::window_options()
                },
                cx,
                |window, cx| {
                    theme::follow_system_appearance(window);
                    let shell = cx.new(|cx| {
                        let mut shell = Shell::new(
                            volumes,
                            log_dir.clone(),
                            layout.clone(),
                            ui_scale,
                            drive_modes.clone(),
                            charts,
                            shell::ShellStart {
                                scan: scan.clone(),
                                key_focus: cx.focus_handle(),
                                saved_searches: app_config.saved_searches.clone(),
                                search_history: app_config.search_history.clone(),
                                bookmarks: app_config.bookmarks.clone(),
                                recent_locations: app_config.recent_locations.clone(),
                                reduced_motion: app_config.reduced_motion,
                                debug_logging: app_config.debug_logging,
                                color_mode: app_config.color_mode,
                                treemap_colors: app_config.treemap_colors.clone(),
                                treemap_legend: app_config.treemap_legend,
                                delete_card_corner: app_config.delete_card_corner,
                                shortcuts: app_config.shortcuts.clone(),
                                tree_column_widths: app_config.tree_column_widths.clone(),
                                tree_column_visibility: app_config.tree_column_visibility.clone(),
                                keep_last_scan: app_config.keep_last_scan,
                            },
                        );
                        shell.watch_config(cx);
                        if let Some(folder) = start_folder {
                            shell.open_start_folder(folder, cx);
                        }
                        // After the folder above, which wins. A rejected file does not say
                        // whether the kept scans may be deleted, so they are left alone.
                        if !config_rejected {
                            shell.open_last_scan(cx);
                        }
                        shell
                    });
                    if !app_config.tour_seen {
                        let shell = shell.clone();
                        // Dialogs need the window's root view, which exists after this returns.
                        window.defer(cx, move |window, cx| {
                            shell.update(cx, |shell, cx| shell.start_tour(window, cx));
                        });
                    }
                    shell
                },
            ) {
                tracing::error!(%error, "could not open the main window");
                cx.quit();
            }
        });

    Ok(())
}
