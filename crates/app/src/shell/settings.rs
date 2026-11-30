//! Settings, opened as a modal dialog. gpui-kit's `WindowExt::open_dialog` mounts it through the
//! window's `Root`, which supplies the overlay, Escape to close and the close button. The panel
//! itself is gpui-kit's `Settings` component.

use gpui_kit::component::{
    WindowExt as _,
    button::Button,
    setting::{SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage, Settings},
    *,
};
use gpui_kit::*;
use timberstat_core::{
    config::ThemePreference,
    config::{self, UI_SCALE_MAX, UI_SCALE_MIN},
    relayout::RelayoutMode,
    view_depth::MAX_VIEW_DEPTH,
};

use super::{Shell, widgets::Palette};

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
        self.open_settings_at(0, window, cx);
    }

    /// Opens Settings on `page`, used by the Tools shortcut entry.
    pub(super) fn open_settings_at(
        &mut self,
        page: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity();
        let log_dir = self.log_dir.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let read_shell = shell.clone();
            let write_shell = shell.clone();
            let relayout_read = shell.clone();
            let relayout_write = shell.clone();
            let shortcuts_shell = shell.clone();
            let log_dir = log_dir.clone();
            let panel = Settings::new("settings")
                .default_selected_index(SelectIndex {
                    page_ix: page,
                    group_ix: None,
                })
                .pages(vec![
                SettingPage::new("General").default_open(true).groups(vec![
                    SettingGroup::new().title("Appearance").items(vec![
                        SettingItem::new(
                            "UI scale",
                            SettingField::dropdown(
                                ui_scale_choices(),
                                move |app: &App| {
                                    format!("{:.2}", read_shell.read(app).ui_scale).into()
                                },
                                move |value: SharedString, cx: &mut App| {
                                    if let Ok(scale) = value.parse::<f32>() {
                                        write_shell.update(cx, |shell, cx| {
                                            shell.set_ui_scale(scale, cx)
                                        });
                                    }
                                },
                            ),
                        )
                        .description("Scales text and spacing, from 60% to 150%."),
                        SettingItem::new(
                            "Theme",
                            SettingField::dropdown(
                                vec![
                                    ("system".into(), "Follow the system".into()),
                                    ("light".into(), "Light".into()),
                                    ("dark".into(), "Dark".into()),
                                    ("high_contrast".into(), "High contrast".into()),
                                ],
                                |cx: &App| {
                                    match crate::theme::current_preference(cx) {
                                        ThemePreference::System => "system",
                                        ThemePreference::Light => "light",
                                        ThemePreference::Dark => "dark",
                                        ThemePreference::HighContrast => "high_contrast",
                                    }
                                    .into()
                                },
                                |value: SharedString, cx: &mut App| {
                                    let preference = match value.as_ref() {
                                        "light" => ThemePreference::Light,
                                        "dark" => ThemePreference::Dark,
                                        "high_contrast" => ThemePreference::HighContrast,
                                        _ => ThemePreference::System,
                                    };
                                    crate::theme::set_theme_preference(preference, cx);
                                },
                            ),
                        )
                        .description(
                            "Follow the system switches with Windows or the desktop. High contrast \
                             uses solid colours and a bright focus ring.",
                        ),
                        SettingItem::new(
                            "Accent colour",
                            SettingField::input(
                                |cx: &App| {
                                    crate::theme::current_accent(cx)
                                        .map(|(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"))
                                        .unwrap_or_default()
                                        .into()
                                },
                                |value: SharedString, cx: &mut App| {
                                    let text = value.trim();
                                    let accent = if text.is_empty() {
                                        None
                                    } else {
                                        config::parse_hex_color(text)
                                    };
                                    // Invalid text is not a colour: keep the current accent rather
                                    // than turning it off by accident.
                                    if text.is_empty() || accent.is_some() {
                                        crate::theme::set_accent_color(accent, cx);
                                    }
                                },
                            ),
                        )
                        .description(
                            "Custom #RRGGBB for controls, links and selection. Empty restores the \
                             theme accent; invalid values are ignored.",
                        ),
                        SettingItem::new(
                            "Treemap colours",
                            SettingField::dropdown(
                                timberstat_core::config::ColorMode::ALL
                                    .iter()
                                    .map(|mode| (format!("{mode:?}").into(), mode.label().into()))
                                    .collect(),
                                {
                                    let shell = shell.clone();
                                    move |app: &App| format!("{:?}", shell.read(app).color_mode).into()
                                },
                                {
                                    let shell = shell.clone();
                                    move |value: SharedString, cx: &mut App| {
                                        let mode = timberstat_core::config::ColorMode::ALL
                                            .into_iter()
                                            .find(|mode| format!("{mode:?}") == value.as_ref());
                                        if let Some(mode) = mode {
                                            shell.update(cx, |shell, cx| shell.set_color_mode(mode, cx));
                                        }
                                    }
                                },
                            ),
                        )
                        .description(
                            "Kind of data: code, caches, build output, media and more; files take \
                             the colour of the folder that defines them. Age: how long ago files \
                             changed. Press T on the treemap to switch.",
                        ),
                        SettingItem::new(
                            "Reduce motion",
                            SettingField::switch(
                                {
                                    let shell = shell.clone();
                                    move |app: &App| shell.read(app).reduced_motion
                                },
                                {
                                    let shell = shell.clone();
                                    move |on: bool, cx: &mut App| {
                                        shell.update(cx, |shell, cx| shell.set_reduced_motion(on, cx))
                                    }
                                },
                            ),
                        )
                        .description(
                            "Live charts jump to each new layout during a scan instead of animating.",
                        ),
                    ]),
                    SettingGroup::new().title("Scanning").items(vec![
                        SettingItem::new(
                            "Leave out file types",
                            SettingField::input(
                                {
                                    let shell = shell.clone();
                                    move |app: &App| shell.read(app).exclude_extensions.join(", ").into()
                                },
                                {
                                    let shell = shell.clone();
                                    move |value: SharedString, cx: &mut App| {
                                        shell.update(cx, |shell, cx| {
                                            let folders = shell.exclude_paths.clone();
                                            shell.set_exclusions(vec![value.to_string()], folders, cx);
                                        });
                                    }
                                },
                            ),
                        )
                        .description(
                            "Comma-separated, without dots: iso, tmp, log. Every walk and Fast \
                             scan leaves these files out. Applies from the next scan.",
                        ),
                        SettingItem::new(
                            "Leave out folders",
                            SettingField::input(
                                {
                                    let shell = shell.clone();
                                    move |app: &App| {
                                        let folders: Vec<String> = shell
                                            .read(app)
                                            .exclude_paths
                                            .iter()
                                            .map(|path| path.display().to_string())
                                            .collect();
                                        folders.join("; ").into()
                                    }
                                },
                                {
                                    let shell = shell.clone();
                                    move |value: SharedString, cx: &mut App| {
                                        let folders: Vec<std::path::PathBuf> = value
                                            .split(';')
                                            .map(str::trim)
                                            .filter(|part| !part.is_empty())
                                            .map(std::path::PathBuf::from)
                                            .collect();
                                        shell.update(cx, |shell, cx| {
                                            let types = shell.exclude_extensions.clone();
                                            shell.set_exclusions(types, folders, cx);
                                        });
                                    }
                                },
                            ),
                        )
                        .description(
                            "Full paths separated by semicolons: D:\\Games; C:\\Temp. Everything \
                             beneath them is left out. Applies from the next scan.",
                        ),
                        SettingItem::new(
                            "Sunburst rings",
                            SettingField::dropdown(
                                depth_choices(),
                                {
                                    let shell = shell.clone();
                                    move |app: &App| shell.read(app).rings_base.to_string().into()
                                },
                                {
                                    let shell = shell.clone();
                                    move |value: SharedString, cx: &mut App| {
                                        if let Ok(rings) = value.parse::<u32>() {
                                            shell.update(cx, |shell, cx| {
                                                shell.set_sunburst_rings(rings, cx)
                                            });
                                        }
                                    }
                                },
                            ),
                        )
                        .description("Folder levels drawn as rings before zooming."),
                        SettingItem::new(
                            "Treemap depth",
                            SettingField::dropdown(
                                depth_choices(),
                                {
                                    let shell = shell.clone();
                                    move |app: &App| shell.read(app).depth_base.to_string().into()
                                },
                                {
                                    let shell = shell.clone();
                                    move |value: SharedString, cx: &mut App| {
                                        if let Ok(depth) = value.parse::<u32>() {
                                            shell.update(cx, |shell, cx| {
                                                shell.set_treemap_depth(depth, cx)
                                            });
                                        }
                                    }
                                },
                            ),
                        )
                        .description("Folder levels nested before zooming. Saved to config.json."),
                    ]),
                    SettingGroup::new().title("Live charts").item(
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
                                        relayout_write
                                            .update(cx, |shell, cx| shell.set_relayout(mode, cx));
                                    }
                                },
                            ),
                        )
                        .description(
                            "How often the treemap, sunburst and pie redraw during a folder walk.                              Off skips live charts for the fastest scan; the charts draw when it                              ends. Applies from the next scan.",
                        ),
                    ),
                ]),
                super::settings_theme::themes_page(shell.clone()),
                SettingPage::new("Shortcuts")
                    .description("Change, remove or restore keys. Changes save immediately.")
                    .groups(vec![SettingGroup::new().title("Key bindings").item(
                        SettingItem::render({
                            let shell = shortcuts_shell.clone();
                            move |_, _, cx: &mut App| {
                                let shell = shell.clone();
                                let p = Palette::from_app(cx);
                                super::shortcuts::panel(shell.read(cx), p, shell)
                            }
                        })
                        .keywords(["shortcuts", "key bindings", "keybinds"]),
                    )]),
                SettingPage::new("Diagnostics").groups(vec![
                    SettingGroup::new().title("Logs").item(SettingItem::new(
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
                    )),
                ]),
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

    /// Sets what the treemap's colours mean, and saves it.
    pub fn set_color_mode(
        &mut self,
        mode: timberstat_core::config::ColorMode,
        cx: &mut Context<Self>,
    ) {
        self.color_mode = mode;
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_color_mode(&path, mode) {
                    tracing::error!(%error, "colour mode changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "colour mode changed but no config path is available")
            }
        }
        cx.notify();
    }

    /// Next colour mode (the `t` key and View menu).
    pub fn cycle_color_mode(&mut self, cx: &mut Context<Self>) {
        let next = self.color_mode.next();
        self.set_color_mode(next, cx);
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
