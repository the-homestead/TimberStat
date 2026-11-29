//! Light, dark and high-contrast theme handling, the custom accent colour, and persisting the
//! user's choice.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::{scroll::ScrollbarMode, *};
use gpui_kit::*;
use timberstat_core::config::{self, ThemePreference};

/// The `accent_color` from config, kept so a later theme change (for example the toggle) can
/// re-apply it. `None` keeps the theme's own accent.
#[derive(Clone, Copy, Default)]
struct Accent(Option<(u8, u8, u8)>);

impl Global for Accent {}

/// The preference in force, so a system appearance change knows whether to follow it.
#[derive(Clone, Copy, Default)]
struct Preference(ThemePreference);

impl Global for Preference {}

/// Applies a stored preference and accent to the live GPUI theme.
pub fn apply_theme(preference: ThemePreference, accent: Option<(u8, u8, u8)>, cx: &mut App) {
    cx.set_global(Accent(accent));
    cx.set_global(Preference(preference));
    match preference {
        ThemePreference::Light => Theme::change(ThemeMode::Light, None, cx),
        ThemePreference::Dark => Theme::change(ThemeMode::Dark, None, cx),
        ThemePreference::System => Theme::sync_system_appearance(None, cx),
        // High contrast is a dark surface with the palette below.
        ThemePreference::HighContrast => Theme::change(ThemeMode::Dark, None, cx),
    }
    let high_contrast = preference == ThemePreference::HighContrast;
    if high_contrast {
        apply_high_contrast(cx);
    }
    if let Some(parts) = accent {
        apply_accent(parts, high_contrast, cx);
    }
    // Scrollbars stay visible, so a list that holds more than it shows says so. Through
    // `set_scrollbar_mode`, so the base theme the scrollbars read is updated too.
    Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
}

/// Applies `preference` with the accent already in force, and saves it.
pub fn set_theme_preference(preference: ThemePreference, cx: &mut App) {
    let accent = cx.try_global::<Accent>().copied().unwrap_or_default().0;
    apply_theme(preference, accent, cx);
    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_theme_preference(&path, preference) {
                tracing::error!(%error, "theme changed but could not be persisted");
            }
        }
        Err(error) => tracing::error!(%error, "theme changed but no config path is available"),
    }
}

/// The preference in force.
pub fn current_preference(cx: &App) -> ThemePreference {
    cx.try_global::<Preference>().copied().unwrap_or_default().0
}

/// The custom accent in force, or `None` when the theme's own accent is used.
pub fn current_accent(cx: &App) -> Option<(u8, u8, u8)> {
    cx.try_global::<Accent>().copied().unwrap_or_default().0
}

/// Applies and persists a custom accent. `None` restores the theme's own accent.
pub fn set_accent_color(accent: Option<(u8, u8, u8)>, cx: &mut App) {
    let preference = current_preference(cx);
    apply_theme(preference, accent, cx);
    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_accent_color(&path, accent) {
                tracing::error!(%error, "accent colour changed but could not be saved");
            }
        }
        Err(error) => {
            tracing::error!(%error, "accent colour changed but no config path is available")
        }
    }
}

/// Follows the operating system's light or dark switch while the preference is System.
pub fn follow_system_appearance(window: &mut Window) {
    window
        .observe_window_appearance(|window, cx| {
            if current_preference(cx) == ThemePreference::System {
                let accent = cx.try_global::<Accent>().copied().unwrap_or_default().0;
                Theme::sync_system_appearance(Some(window), cx);
                if let Some(parts) = accent {
                    apply_accent(parts, false, cx);
                }
                Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
                window.refresh();
            }
        })
        .detach();
}

/// Flips between light and dark, then persists the explicit choice.
pub fn toggle_theme(cx: &mut App) {
    let dark = cx.theme().is_dark();
    let next = if dark {
        ThemePreference::Light
    } else {
        ThemePreference::Dark
    };
    tracing::info!(from_dark = dark, to = ?next, "theme toggle clicked");
    let accent = cx.try_global::<Accent>().copied().unwrap_or_default().0;
    apply_theme(next, accent, cx);

    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_theme_preference(&path, next) {
                tracing::error!(%error, "theme changed but could not be persisted");
            }
        }
        Err(error) => tracing::error!(%error, "theme changed but no config path is available"),
    }
}

/// Logs every change of light/dark mode, whoever makes it. A mode change that no click
/// asked for shows up in the log next to the click that preceded it.
pub fn log_mode_changes(cx: &mut App) {
    let last = Rc::new(Cell::new(cx.theme().is_dark()));
    cx.observe_global::<Theme>(move |cx| {
        let dark = cx.theme().is_dark();
        if last.replace(dark) != dark {
            tracing::info!(dark, "theme mode changed");
        }
    })
    .detach();
}

/// Solid, high-contrast colours: black surfaces, white text, a visible border on every control,
/// and a yellow focus ring that stands out from the content.
fn apply_high_contrast(cx: &mut App) {
    let ink: Hsla = rgb(0x000000).into();
    let paper: Hsla = rgb(0xffffff).into();
    let signal: Hsla = rgb(0xffd60a).into();
    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        colors.background = ink;
        colors.foreground = paper;
        colors.list = ink;
        colors.popover = ink;
        colors.popover_foreground = paper;
        colors.muted_foreground = rgb(0xd4d4d4).into();
        colors.border = rgb(0xcccccc).into();
        colors.input = rgb(0xcccccc).into();
        colors.ring = signal;
        colors.warning = signal;
        colors.danger = rgb(0xff6b6b).into();
        colors.primary = signal;
        colors.primary_hover = rgb(0xffe566).into();
        colors.primary_active = rgb(0xe6c000).into();
        colors.primary_foreground = ink;
        colors.selection = rgb(0x003a75).into();
        colors.link = rgb(0x7fd0ff).into();
        colors.chart_1 = rgb(0x00e5ff).into();
        colors.chart_2 = rgb(0xffd60a).into();
        colors.chart_3 = rgb(0xff6bd6).into();
        colors.chart_4 = rgb(0x7cfc00).into();
        colors.chart_5 = rgb(0xff8c00).into();
    });
}

/// Recolours the accent: primary controls, links and selection. The focus ring follows the
/// accent too, unless high contrast is on, where the ring keeps its own bright colour.
fn apply_accent(parts: (u8, u8, u8), keep_ring: bool, cx: &mut App) {
    let (r, g, b) = parts;
    let accent: Hsla = rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into();
    let text_on_accent: Hsla = if relative_luminance(r, g, b) > 0.45 {
        rgb(0x000000).into()
    } else {
        rgb(0xffffff).into()
    };
    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        colors.primary = accent;
        colors.primary_hover = accent.opacity(0.85);
        colors.primary_active = accent.opacity(0.7);
        colors.primary_foreground = text_on_accent;
        colors.link = accent;
        colors.link_hover = accent.opacity(0.85);
        colors.link_active = accent.opacity(0.7);
        colors.caret = accent;
        colors.selection = accent.opacity(0.35);
        colors.list_active_border = accent;
        if !keep_ring {
            colors.ring = accent;
        }
    });
}

/// Perceived brightness from 0 (black) to 1 (white), used to pick black or white text.
fn relative_luminance(r: u8, g: u8, b: u8) -> f32 {
    (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) / 255.0
}
