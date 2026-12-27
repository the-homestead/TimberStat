//! Settings, opened as a modal dialog. gpui-kit's `WindowExt::open_dialog` mounts it through the
//! window's `Root`, which supplies the overlay, Escape to close and the close button. The panel
//! itself is gpui-kit's `Settings` component.
//!
//! Pages, in order. Each groups one kind of choice, and every color choice lives on the
//! Themes or Treemap colors page:
//! - Display and motion: UI scale and reduced motion.
//! - Themes: theme mode (light, dark, high contrast), palette, accent and corner radius.
//! - Treemap colors: what the colors mean, the palette, folder swatches and each kind's color.
//! - Charts and scanning: what a scan leaves out, and how the charts draw.
//! - Shortcuts, then Diagnostics.

use std::sync::Arc;

use gpui_kit::component::{
    WindowExt as _,
    button::Button,
    color_picker::{ColorPicker, ColorPickerState},
    setting::{SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage, Settings},
    *,
};
use gpui_kit::*;
use timberstat_core::{
    config::{self, ColorMode, TreemapColors, UI_SCALE_MAX, UI_SCALE_MIN},
    relayout::RelayoutMode,
    view_depth::MAX_VIEW_DEPTH,
};

use super::{
    Shell,
    color_pickers::{ColorPickers, sync_color_pickers},
    treemap::color::{self, Scheme},
    widgets::Palette,
};

/// Settings page indexes, in the order the panel lists them.
pub(super) const PAGE_APPEARANCE: usize = 0;
#[cfg(test)]
pub(super) const PAGE_THEMES: usize = 1;
#[cfg(test)]
pub(super) const PAGE_TREEMAP_COLORS: usize = 2;
#[cfg(test)]
pub(super) const PAGE_CHARTS: usize = 3;
pub(super) const PAGE_SHORTCUTS: usize = 4;
#[cfg(test)]
pub(super) const PAGE_DIAGNOSTICS: usize = 5;

fn ui_scale_choices() -> Vec<(SharedString, SharedString)> {
    let steps = ((UI_SCALE_MAX - UI_SCALE_MIN) / 0.05).round() as usize;
    (0..=steps)
        .map(|index| {
            let value = UI_SCALE_MIN + index as f32 * 0.05;
            (
                format!("{value:.2}").into(),
                format!("{:.0}%", value * 100.0).into(),
            )
        })
        .collect()
}

fn depth_choices() -> Vec<(SharedString, SharedString)> {
    (1..=MAX_VIEW_DEPTH)
        .map(|depth| (depth.to_string().into(), depth.to_string().into()))
        .collect()
}

impl Shell {
    /// Opens the settings dialog. Its fields read the live shell state on every build, so a change
    /// shows at once.
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(PAGE_APPEARANCE, window, cx);
    }

    /// Opens Settings on `page` (one of the `PAGE_*` indexes).
    pub(super) fn open_settings_at(
        &mut self,
        page: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity();
        let log_dir = self.log_dir.clone();
        let pickers = self.ensure_color_pickers(window, cx);
        self.ensure_shortcut_focus(cx);
        window.open_dialog(cx, move |dialog, window, cx| {
            sync_color_pickers(&shell, &pickers, window, cx);
            let panel = Settings::new("settings")
                .default_selected_index(SelectIndex {
                    page_ix: page,
                    group_ix: None,
                })
                .pages(vec![
                    appearance_page(&shell),
                    super::settings_theme::themes_page(shell.clone(), pickers.clone()),
                    treemap_colors_page(&shell, &pickers),
                    charts_page(&shell),
                    shortcuts_page(&shell),
                    diagnostics_page(&shell, log_dir.clone()),
                ]);
            dialog
                .title("Settings")
                .w(px(820.))
                .h(px(640.))
                .child(panel)
        });
    }

    /// Sets how often the live charts relayout during a walk, and saves it. The walk reads the
    /// setting when it starts, so a change applies from the next scan.
    pub fn set_relayout(&mut self, mode: RelayoutMode, cx: &mut Context<Self>) {
        self.relayout = mode;
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_relayout(&path, mode) {
                    tracing::error!(%error, "relayout changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "relayout changed but no config path is available");
            }
        }
        cx.notify();
    }

    fn save_view_depths(&mut self, cx: &mut Context<Self>) {
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) =
                    config::store_view_depths(&path, self.rings_base, self.depth_base)
                {
                    tracing::error!(%error, "chart depths changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "chart depths changed but no config path is available")
            }
        }
        cx.notify();
    }

    /// Sets the sunburst ring count before zooming, and saves both chart depths.
    pub fn set_sunburst_rings(&mut self, rings: u32, cx: &mut Context<Self>) {
        self.rings_base = timberstat_core::view_depth::clamp_view_depth(rings);
        self.save_view_depths(cx);
    }

    /// Sets the treemap nesting depth before zooming, and saves both chart depths.
    pub fn set_treemap_depth(&mut self, depth: u32, cx: &mut Context<Self>) {
        self.depth_base = timberstat_core::view_depth::clamp_view_depth(depth);
        self.save_view_depths(cx);
    }

    /// Sets what the treemap's colors mean, and saves it.
    pub fn set_color_mode(&mut self, mode: ColorMode, cx: &mut Context<Self>) {
        self.color_mode = mode;
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_color_mode(&path, mode) {
                    tracing::error!(%error, "color mode changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "color mode changed but no config path is available")
            }
        }
        cx.notify();
    }

    /// Next color mode (the `t` key and View menu).
    pub fn cycle_color_mode(&mut self, cx: &mut Context<Self>) {
        let next = self.color_mode.next();
        self.set_color_mode(next, cx);
    }

    /// Replaces the treemap palette and color overrides, applies them at once, and saves them.
    pub fn set_treemap_colors(&mut self, colors: TreemapColors, cx: &mut Context<Self>) {
        self.set_treemap_colors_in_memory(colors.clone());
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_treemap_colors(&path, colors) {
                    tracing::error!(%error, "treemap colors changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "treemap colors changed but no config path is available")
            }
        }
        cx.notify();
    }

    /// Changes the treemap colors through `change`, and saves them only when `change` reports
    /// that something actually changed.
    pub(super) fn update_treemap_colors(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TreemapColors) -> bool,
    ) {
        let mut colors = self.treemap_colors.clone();
        if change(&mut colors) {
            self.set_treemap_colors(colors, cx);
        }
    }

    /// Applies treemap colors without saving them (config reload).
    pub(super) fn set_treemap_colors_in_memory(&mut self, colors: TreemapColors) {
        self.treemap_scheme = Arc::new(Scheme::from_config(&colors));
        self.treemap_colors = colors;
    }

    /// Turns chart animation off or on, and saves it.
    pub fn set_reduced_motion(&mut self, on: bool, cx: &mut Context<Self>) {
        self.set_reduced_motion_in_memory(on);
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_reduced_motion(&path, on) {
                    tracing::error!(%error, "reduced motion changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "reduced motion changed but no config path is available")
            }
        }
        cx.notify();
    }

    /// Applies reduced motion without saving (config reload).
    pub(super) fn set_reduced_motion_in_memory(&mut self, on: bool) {
        self.reduced_motion = on;
        if on {
            self.tween_task = None;
            self.chart_tweens.borrow_mut().clear();
        }
    }

    /// Turns detailed debug logging on or off, applies it at once, and saves it.
    pub fn set_debug_logging(&mut self, on: bool, cx: &mut Context<Self>) {
        self.debug_logging = on;
        timberstat_core::logging::set_debug(on);
        tracing::info!(enabled = on, "debug logging changed");
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_debug_logging(&path, on) {
                    tracing::error!(%error, "debug logging changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "debug logging changed but no config path is available");
            }
        }
        cx.notify();
    }

    /// Applies the debug-logging setting without saving (config reload).
    pub(super) fn set_debug_logging_in_memory(&mut self, on: bool) {
        self.debug_logging = on;
        timberstat_core::logging::set_debug(on);
    }

    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        let scale = config::clamp_ui_scale(scale);
        self.ui_scale = scale;
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_ui_scale(&path, scale) {
                    tracing::error!(%error, "UI scale changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "UI scale changed but no config path is available")
            }
        }
        cx.notify();
    }
}

/// Display and motion: text size and reduced motion. Theme mode, palette and accent are on Themes.
fn appearance_page(shell: &Entity<Shell>) -> SettingPage {
    let read_shell = shell.clone();
    let write_shell = shell.clone();
    SettingPage::new("Display and motion")
        .default_open(true)
        .description(
            "Text size and motion. Both are accessibility settings. The theme mode is on Themes.",
        )
        .groups(vec![SettingGroup::new().title("Size and motion").items(
            vec![
                SettingItem::new(
                    "UI scale",
                    SettingField::dropdown(
                        ui_scale_choices(),
                        move |app: &App| format!("{:.2}", read_shell.read(app).ui_scale).into(),
                        move |value: SharedString, cx: &mut App| {
                            if let Ok(scale) = value.parse::<f32>() {
                                write_shell.update(cx, |shell, cx| shell.set_ui_scale(scale, cx));
                            }
                        },
                    ),
                )
                .description("Scales text and spacing, from 60% to 150%."),
                reduce_motion_item(shell),
            ],
        )])
}

fn reduce_motion_item(shell: &Entity<Shell>) -> SettingItem {
    let read_shell = shell.clone();
    let write_shell = shell.clone();
    SettingItem::new(
        "Reduce motion",
        SettingField::switch(
            move |app: &App| read_shell.read(app).reduced_motion,
            move |on: bool, cx: &mut App| {
                write_shell.update(cx, |shell, cx| shell.set_reduced_motion(on, cx));
            },
        ),
    )
    .description("Live charts jump to each new layout during a scan instead of animating.")
}

fn treemap_colors_page(shell: &Entity<Shell>, pickers: &ColorPickers) -> SettingPage {
    let kind_items: Vec<SettingItem> = pickers
        .kinds
        .iter()
        .map(|(kind, picker)| picker_item(kind.label(), picker))
        .collect();

    SettingPage::new("Treemap colors")
        .description(
            "Choose what the treemap's colors mean, then the colors themselves. Each color has a \
             picker. Changes apply at once and are saved to config.json.",
        )
        .groups(vec![
            SettingGroup::new()
                .title("Color by")
                .items(vec![color_by_item(shell), palette_item(shell)]),
            SettingGroup::new()
                .title("Folder colors")
                .items(vec![swatches_item(pickers)]),
            SettingGroup::new()
                .title("Kind of data colors")
                .items(kind_items),
            SettingGroup::new()
                .title("Reset")
                .items(vec![reset_colors_item(shell, pickers)]),
        ])
}

/// One color picker as a setting row.
fn picker_item(title: &'static str, picker: &Entity<ColorPickerState>) -> SettingItem {
    let picker = picker.clone();
    SettingItem::new(
        title,
        SettingField::render(move |_, _, _| ColorPicker::new(&picker).accessibility_label(title)),
    )
}

fn color_by_item(shell: &Entity<Shell>) -> SettingItem {
    let read_shell = shell.clone();
    let write_shell = shell.clone();
    SettingItem::new(
        "Color by",
        SettingField::dropdown(
            ColorMode::ALL
                .iter()
                .map(|mode| (format!("{mode:?}").into(), mode.label().into()))
                .collect(),
            move |app: &App| format!("{:?}", read_shell.read(app).color_mode).into(),
            move |value: SharedString, cx: &mut App| {
                let mode = ColorMode::ALL
                    .into_iter()
                    .find(|mode| format!("{mode:?}") == value.as_ref());
                if let Some(mode) = mode {
                    write_shell.update(cx, |shell, cx| shell.set_color_mode(mode, cx));
                }
            },
        ),
    )
    .description(
        "Kind of data: code, caches, build output, media and more; files take the color of the \
         folder that defines them. Age: how long ago files changed. Folder: each top folder its \
         own color. Press T on the treemap to switch.",
    )
}

/// The palette presets, plus Custom, which uses the folder swatches typed below.
fn palette_item(shell: &Entity<Shell>) -> SettingItem {
    let mut choices: Vec<(SharedString, SharedString)> = color::PRESETS
        .iter()
        .map(|(id, label)| ((*id).into(), (*label).into()))
        .collect();
    choices.push((color::CUSTOM_PALETTE.into(), "Custom".into()));

    let read_shell = shell.clone();
    let write_shell = shell.clone();
    SettingItem::new(
        "Palette",
        SettingField::dropdown(
            choices,
            move |app: &App| {
                read_shell
                    .read(app)
                    .treemap_colors
                    .palette
                    .clone()
                    .unwrap_or_else(|| "spectrum".to_owned())
                    .into()
            },
            move |value: SharedString, cx: &mut App| {
                write_shell.update(cx, |shell, cx| {
                    shell.update_treemap_colors(cx, |colors| {
                        let palette = match value.as_ref() {
                            "spectrum" => None,
                            other => Some(other.to_owned()),
                        };
                        let changed = colors.palette != palette;
                        colors.palette = palette;
                        changed
                    });
                });
            },
        ),
    )
    .description(
        "Used by Color by Folder. Colorblind-safe is Okabe-Ito, built to stay distinct under \
         common color-vision differences.",
    )
}

fn swatches_item(pickers: &ColorPickers) -> SettingItem {
    let slots = pickers.swatches.clone();
    SettingItem::new(
        "Folder swatches",
        SettingField::render(move |_, _, _| {
            let mut row = h_flex().gap_2().flex_wrap();
            for (index, picker) in slots.iter().enumerate() {
                row = row.child(
                    ColorPicker::new(picker)
                        .accessibility_label(format!("Folder color {}", index + 1)),
                );
            }
            row
        }),
    )
    .description(
        "Filled slots, in order, are the folder colors. Filling a slot selects the Custom palette. \
         A slot is emptied only by Restore defaults.",
    )
}

fn reset_colors_item(shell: &Entity<Shell>, pickers: &ColorPickers) -> SettingItem {
    let shell = shell.clone();
    let pickers = pickers.clone();
    SettingItem::new(
        "Default colors",
        SettingField::render(move |_, _, _| {
            let shell = shell.clone();
            let pickers = pickers.clone();
            Button::new("reset-treemap-colors")
                .outline()
                .small()
                .label("Restore defaults")
                .on_click(move |_, window, cx| {
                    shell.update(cx, |shell, cx| {
                        shell.set_treemap_colors(TreemapColors::default(), cx)
                    });
                    sync_color_pickers(&shell, &pickers, window, cx);
                })
        }),
    )
    .description("Spectrum palette, default kind colors, and no folder swatches.")
}

/// Charts and scanning: what a scan leaves out, and how the charts draw while it runs.
fn charts_page(shell: &Entity<Shell>) -> SettingPage {
    let exclude_types_read = shell.clone();
    let exclude_types_write = shell.clone();
    let exclude_folders_read = shell.clone();
    let exclude_folders_write = shell.clone();
    let folder_names_read = shell.clone();
    let folder_names_write = shell.clone();
    let threads_read = shell.clone();
    let threads_write = shell.clone();
    let hidden_read = shell.clone();
    let hidden_write = shell.clone();
    let hardlinks_read = shell.clone();
    let hardlinks_write = shell.clone();
    let rings_read = shell.clone();
    let rings_write = shell.clone();
    let depth_read = shell.clone();
    let depth_write = shell.clone();
    let relayout_read = shell.clone();
    let relayout_write = shell.clone();

    SettingPage::new("Charts and scanning")
        .description("What a scan leaves out, and how the charts are drawn.")
        .groups(vec![
            SettingGroup::new().title("Scanning").items(vec![
                SettingItem::new(
                    "Leave out file types",
                    SettingField::input(
                        move |app: &App| {
                            exclude_types_read
                                .read(app)
                                .exclude_extensions
                                .join(", ")
                                .into()
                        },
                        move |value: SharedString, cx: &mut App| {
                            exclude_types_write.update(cx, |shell, cx| {
                                let folders = shell.exclude_paths.clone();
                                shell.set_exclusions(vec![value.to_string()], folders, cx);
                            });
                        },
                    ),
                )
                .description(
                    "Comma-separated, without dots: iso, tmp, log. Every walk and Fast scan leaves \
                     these files out. Applies from the next scan.",
                ),
                SettingItem::new(
                    "Leave out folders",
                    SettingField::input(
                        move |app: &App| {
                            let folders: Vec<String> = exclude_folders_read
                                .read(app)
                                .exclude_paths
                                .iter()
                                .map(|path| path.display().to_string())
                                .collect();
                            folders.join("; ").into()
                        },
                        move |value: SharedString, cx: &mut App| {
                            let folders: Vec<std::path::PathBuf> = value
                                .split(';')
                                .map(str::trim)
                                .filter(|part| !part.is_empty())
                                .map(std::path::PathBuf::from)
                                .collect();
                            exclude_folders_write.update(cx, |shell, cx| {
                                let types = shell.exclude_extensions.clone();
                                shell.set_exclusions(types, folders, cx);
                            });
                        },
                    ),
                )
                .description(
                    "Full paths separated by semicolons: D:\\Games; C:\\Temp. Everything beneath \
                     them is left out. Applies from the next scan.",
                ),
                SettingItem::new(
                    "Leave out folder names",
                    SettingField::input(
                        move |app: &App| {
                            folder_names_read
                                .read(app)
                                .exclude_folder_names
                                .join(", ")
                                .into()
                        },
                        move |value: SharedString, cx: &mut App| {
                            let names: Vec<String> = value
                                .split(',')
                                .map(str::trim)
                                .filter(|part| !part.is_empty())
                                .map(str::to_owned)
                                .collect();
                            folder_names_write.update(cx, |shell, cx| {
                                shell.set_exclude_folder_names(names, cx)
                            });
                        },
                    ),
                )
                .description(
                    "Folder names skipped wherever they appear, separated by commas: node_modules, \
                     target. System Volume Information is always skipped. Applies from the next scan.",
                ),
                SettingItem::new(
                    "Worker threads",
                    SettingField::dropdown(
                        vec![
                            ("0".into(), "Auto".into()),
                            ("1".into(), "1".into()),
                            ("2".into(), "2".into()),
                            ("4".into(), "4".into()),
                            ("8".into(), "8".into()),
                            ("12".into(), "12".into()),
                            ("16".into(), "16".into()),
                            ("24".into(), "24".into()),
                            ("32".into(), "32".into()),
                            ("48".into(), "48".into()),
                            ("64".into(), "64".into()),
                        ],
                        move |app: &App| threads_read.read(app).scan_threads.to_string().into(),
                        move |value: SharedString, cx: &mut App| {
                            if let Ok(threads) = value.parse::<u32>() {
                                threads_write
                                    .update(cx, |shell, cx| shell.set_scan_threads(threads, cx));
                            }
                        },
                    ),
                )
                .description(
                    "Folders listed at the same time. Auto uses twice the logical cores, capped at \
                     32. Lower values reduce disk contention on a slow or busy drive. Applies from \
                     the next scan.",
                ),
                SettingItem::new(
                    "Skip hidden and system entries",
                    SettingField::switch(
                        move |app: &App| hidden_read.read(app).skip_hidden,
                        move |on: bool, cx: &mut App| {
                            hidden_write.update(cx, |shell, cx| {
                                shell.set_scan_skip_hidden(on, cx)
                            });
                        },
                    ),
                )
                .description(
                    "Leaves hidden and system files and folders out of the scan and its totals. \
                     On Unix a leading dot marks a hidden entry. Applies from the next scan.",
                ),
                SettingItem::new(
                    "Count hard links once",
                    SettingField::switch(
                        move |app: &App| hardlinks_read.read(app).track_hardlinks,
                        move |on: bool, cx: &mut App| {
                            hardlinks_write.update(cx, |shell, cx| {
                                shell.set_scan_track_hardlinks(on, cx)
                            });
                        },
                    ),
                )
                .description(
                    "Charges a file with several links to its space on disk only once. Turning \
                     this off counts every link and skips the per-file identity set, which is \
                     faster on drives with millions of files. Applies from the next scan.",
                ),
            ]),
            SettingGroup::new().title("Charts").items(vec![
                SettingItem::new(
                    "Sunburst rings",
                    SettingField::dropdown(
                        depth_choices(),
                        move |app: &App| rings_read.read(app).rings_base.to_string().into(),
                        move |value: SharedString, cx: &mut App| {
                            if let Ok(rings) = value.parse::<u32>() {
                                rings_write.update(cx, |shell, cx| shell.set_sunburst_rings(rings, cx));
                            }
                        },
                    ),
                )
                .description("Folder levels drawn as rings before zooming."),
                SettingItem::new(
                    "Treemap depth",
                    SettingField::dropdown(
                        depth_choices(),
                        move |app: &App| depth_read.read(app).depth_base.to_string().into(),
                        move |value: SharedString, cx: &mut App| {
                            if let Ok(depth) = value.parse::<u32>() {
                                depth_write.update(cx, |shell, cx| shell.set_treemap_depth(depth, cx));
                            }
                        },
                    ),
                )
                .description("Folder levels nested before zooming. Saved to config.json."),
                SettingItem::new(
                    "Update while scanning",
                    SettingField::dropdown(
                        RelayoutMode::ALL
                            .iter()
                            .map(|mode| (mode.as_str().into(), mode.label().into()))
                            .collect(),
                        move |app: &App| relayout_read.read(app).relayout.as_str().into(),
                        move |value: SharedString, cx: &mut App| {
                            if let Some(mode) = RelayoutMode::parse(&value) {
                                relayout_write.update(cx, |shell, cx| shell.set_relayout(mode, cx));
                            }
                        },
                    ),
                )
                .description(
                    "How often the treemap, sunburst and pie redraw during a folder walk. Off skips \
                     live charts for the fastest scan; the charts draw when it ends. Applies from the \
                     next scan.",
                ),
            ]),
        ])
}

fn shortcuts_page(shell: &Entity<Shell>) -> SettingPage {
    let mut groups = Vec::with_capacity(super::shortcuts::GROUPS.len());
    for (index, (title, _)) in super::shortcuts::GROUPS.iter().enumerate() {
        let shell = shell.clone();
        let mut items = Vec::new();
        if index == 0 {
            // Clashes, the save result and the restart reminder sit above the first group.
            let status_shell = shell.clone();
            items.push(SettingItem::render(move |_, _, cx: &mut App| {
                let p = Palette::from_app(cx);
                super::shortcuts::status(status_shell.read(cx), p)
                    .unwrap_or_else(|| div().into_any_element())
            }));
        }
        items.push(
            SettingItem::render(move |_, _, cx: &mut App| {
                let p = Palette::from_app(cx);
                super::shortcuts::group_panel(shell.read(cx), p, shell.clone(), index)
            })
            .keywords(["shortcuts", "key bindings", "keybinds", *title]),
        );
        groups.push(SettingGroup::new().title(*title).items(items));
    }
    SettingPage::new("Shortcuts")
        .description(
            "Click a key to change it, then press the new keys. While it waits, Clear removes the \
             key and Esc cancels. Changes save at once and apply the next time TimberStat starts.",
        )
        .groups(groups)
}

fn diagnostics_page(shell: &Entity<Shell>, log_dir: std::path::PathBuf) -> SettingPage {
    let read_shell = shell.clone();
    let write_shell = shell.clone();
    SettingPage::new("Diagnostics").groups(vec![SettingGroup::new().title("Logs").items(vec![
            SettingItem::new(
                "Detailed debug logs",
                SettingField::switch(
                    move |app: &App| read_shell.read(app).debug_logging,
                    move |on: bool, cx: &mut App| {
                        write_shell.update(cx, |shell, cx| shell.set_debug_logging(on, cx));
                    },
                ),
            )
            .description(
                "Records slow folder listings, live snapshot timing and a per-walk breakdown in \
                the log file. Applies immediately.",
            ),
            SettingItem::new(
                "Log files",
                SettingField::render(move |_, _, _| {
                    let log_dir = log_dir.clone();
                    Button::new("open-logs")
                        .outline()
                        .small()
                        .label("Open folder")
                        .on_click(move |_, _, _| {
                            if let Err(error) = crate::open::open_folder(&log_dir) {
                                tracing::error!(%error, "could not open the log folder");
                            }
                        })
                }),
            ),
        ])])
}

#[cfg(test)]
mod text_tests {
    /// A `\` lost at a line break leaves the next line's indentation inside the text, which
    /// shows as a gap in the middle of a sentence.
    #[test]
    fn settings_text_has_no_runs_of_spaces() {
        let gap = " ".repeat(4);
        let sources = [
            ("settings.rs", include_str!("settings.rs")),
            ("settings_theme.rs", include_str!("settings_theme.rs")),
            ("shortcuts.rs", include_str!("shortcuts.rs")),
        ];
        for (file, source) in sources {
            for (number, line) in source.lines().enumerate() {
                let line = line.trim_start();
                if line.starts_with("//") {
                    continue;
                }
                // Odd pieces between quotes are the text of a string literal.
                for (index, piece) in line.split('"').enumerate() {
                    assert!(
                        index % 2 == 0 || !piece.contains(&gap),
                        "{file}:{}: a run of spaces inside {piece:?}",
                        number + 1
                    );
                }
            }
        }
    }
}
