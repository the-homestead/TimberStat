//! Light, dark, high-contrast and the theme picker's palettes, plus persisting the user's
//! choice.
//!
//! Two layers decide what is painted. The preference (light, dark, system, high contrast) picks
//! the mode; the [`ThemeSelection`] picks a palette on top of it. With no family selected the
//! application keeps gpui-kit's own colors, so an untouched config looks exactly as before.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::{scroll::ScrollbarMode, *};
use gpui_kit::{App, Global, Hsla, SharedString, Window, WindowAppearance, px, rgb};
use timberstat_core::config::{self, ThemePreference};
use timberstat_core::theme_palette::{Palette, Token};
use timberstat_core::theme_selection::ThemeSelection;

/// The `accent_color` from config, kept so a later theme change (for example the toggle) can
/// re-apply it. `None` keeps the theme's own accent.
#[derive(Clone, Copy, Default)]
struct Accent(Option<(u8, u8, u8)>);

impl Global for Accent {}

/// The preference in force, so a system appearance change knows whether to follow it.
#[derive(Clone, Copy, Default)]
struct Preference(ThemePreference);

impl Global for Preference {}

/// The palette selection in force, so the picker can mark the active tile.
#[derive(Clone, Default)]
struct Selection(ThemeSelection);

impl Global for Selection {}

/// Applies a stored preference, palette selection and accent to the live GPUI theme.
pub fn apply_theme(
    preference: ThemePreference,
    selection: &ThemeSelection,
    accent: Option<(u8, u8, u8)>,
    cx: &mut App,
) {
    cx.set_global(Accent(accent));
    cx.set_global(Preference(preference));
    cx.set_global(Selection(selection.clone()));

    let system_dark = system_is_dark(cx);
    let high_contrast = preference == ThemePreference::HighContrast;
    let resolved = selection.resolve(preference, system_dark);

    // The palette decides the mode when there is one: a Catppuccin flavour is light or dark by
    // itself, and the mode only chooses between a shadcn family's two palettes.
    let dark = match (&resolved, high_contrast) {
        (Some(theme), _) => theme.dark,
        (None, true) => true,
        (None, false) => match preference {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System | ThemePreference::HighContrast => system_dark,
        },
    };
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );

    if high_contrast {
        apply_high_contrast(cx);
    } else if let Some(theme) = &resolved {
        apply_palette(theme.palette, cx);
    }
    // The radius is independent of the palette: it has to apply to the Application look too,
    // which carries no palette to set it. Without this the radius picker did nothing until a
    // family was chosen.
    apply_radius(selection.radius, cx);
    // The user's own color wins over the palette's, as it does on the web.
    if let Some(parts) = accent {
        apply_accent(parts, high_contrast, cx);
    }
    // Scrollbars stay visible, so a list that holds more than it shows says so. Through
    // `set_scrollbar_mode`, so the base theme the scrollbars read is updated too.
    Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
    apply_status_text(cx);
}

/// Applies `preference` with the palette and accent already in force, and saves it.
pub fn set_theme_preference(preference: ThemePreference, cx: &mut App) {
    let accent = cx.try_global::<Accent>().copied().unwrap_or_default().0;
    let selection = current_selection(cx);
    apply_theme(preference, &selection, accent, cx);
    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_theme_preference(&path, preference) {
                tracing::error!(%error, "theme changed but could not be persisted");
            }
        }
        Err(error) => tracing::error!(%error, "theme changed but no config path is available"),
    }
}

/// Applies and persists a palette selection, keeping the preference and accent in force.
pub fn set_theme_selection(selection: ThemeSelection, cx: &mut App) {
    let preference = current_preference(cx);
    let accent = cx.try_global::<Accent>().copied().unwrap_or_default().0;
    apply_theme(preference, &selection, accent, cx);
    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_theme_selection(&path, &selection) {
                tracing::error!(%error, "theme selection changed but could not be saved");
            }
        }
        Err(error) => {
            tracing::error!(%error, "theme selection changed but no config path is available")
        }
    }
}

/// The preference in force.
pub fn current_preference(cx: &App) -> ThemePreference {
    cx.try_global::<Preference>().copied().unwrap_or_default().0
}

/// The palette selection in force.
pub fn current_selection(cx: &App) -> ThemeSelection {
    cx.try_global::<Selection>().cloned().unwrap_or_default().0
}

/// The custom accent in force, or `None` when the theme's own accent is used.
pub fn current_accent(cx: &App) -> Option<(u8, u8, u8)> {
    cx.try_global::<Accent>().copied().unwrap_or_default().0
}

/// The derived tokens global.
/// Applies and persists a custom accent. `None` restores the theme's own accent.
pub fn set_accent_color(accent: Option<(u8, u8, u8)>, cx: &mut App) {
    let preference = current_preference(cx);
    let mut selection = current_selection(cx);
    selection.custom_primary = accent
        .map(|(r, g, b)| (u32::from(r) << 24) | (u32::from(g) << 16) | (u32::from(b) << 8) | 0xff);
    apply_theme(preference, &selection, accent, cx);
    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_accent_color(&path, accent) {
                tracing::error!(%error, "accent color changed but could not be saved");
            }
        }
        Err(error) => {
            tracing::error!(%error, "accent color changed but no config path is available")
        }
    }
}

/// Applies and persists a palette selection that carries its own accent, dropping any custom
/// accent so the palette's primary color takes effect.
pub fn set_palette_accent(mut selection: ThemeSelection, cx: &mut App) {
    let preference = current_preference(cx);
    selection.custom_primary = None;
    apply_theme(preference, &selection, None, cx);
    match config::default_config_path() {
        Ok(path) => {
            if let Err(error) = config::store_theme_selection(&path, &selection) {
                tracing::error!(%error, "theme selection changed but could not be saved");
            }
            if let Err(error) = config::store_accent_color(&path, None) {
                tracing::error!(%error, "accent color could not be cleared");
            }
        }
        Err(error) => {
            tracing::error!(%error, "theme selection changed but no config path is available")
        }
    }
}

/// Follows the operating system's light or dark switch while the preference is System.
pub fn follow_system_appearance(window: &mut Window) {
    window
        .observe_window_appearance(|window, cx| {
            if current_preference(cx) == ThemePreference::System {
                let accent = cx.try_global::<Accent>().copied().unwrap_or_default().0;
                let selection = current_selection(cx);
                Theme::sync_system_appearance(Some(window), cx);
                apply_theme(ThemePreference::System, &selection, accent, cx);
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
    set_theme_preference(next, cx);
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

/// Whether the operating system is in dark mode.
fn system_is_dark(cx: &App) -> bool {
    matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Paints a generated palette over gpui-kit's theme, including the corner radius.
///
/// The palette is turned into a [`ThemeConfig`] whose colors mirror the web customizer's
/// 25-token CSS variables, and `apply_config` installs it and switches mode in one step.
fn apply_palette(palette: Palette, cx: &mut App) {
    // Eight hex digits, so a translucent token keeps its alpha. Dropping the alpha turned
    // `rgb(255 255 255 / 10%)` borders into solid white ones.
    let hex = |t: Token| -> SharedString { SharedString::from(format!("#{:08x}", palette.get(t))) };

    // Base color tokens that ThemeConfigColors recognizes.
    let mut colors = gpui_kit::component::theme::ThemeConfigColors::default();
    colors.background = Some(hex(Token::Background));
    colors.foreground = Some(hex(Token::Foreground));
    colors.border = Some(hex(Token::Border));
    colors.input = Some(hex(Token::Input));
    colors.ring = Some(hex(Token::Ring));
    colors.primary = Some(hex(Token::Primary));
    colors.primary_foreground = Some(hex(Token::PrimaryForeground));
    colors.secondary = Some(hex(Token::Secondary));
    colors.secondary_foreground = Some(hex(Token::SecondaryForeground));
    colors.muted = Some(hex(Token::Muted));
    colors.muted_foreground = Some(hex(Token::MutedForeground));
    colors.accent = Some(hex(Token::Accent));
    colors.accent_foreground = Some(hex(Token::AccentForeground));
    colors.list = Some(hex(Token::Card));
    colors.list_hover = Some(hex(Token::Accent));
    colors.link = Some(hex(Token::Primary));
    colors.caret = Some(hex(Token::Primary));

    // Buttons: primary button uses foreground as primary, background as primary_foreground.
    colors.button_primary = Some(hex(Token::Foreground));
    colors.button_primary_foreground = Some(hex(Token::Background));
    colors.button_primary_hover = Some(hex(Token::Foreground));
    colors.button_primary_active = Some(hex(Token::Foreground));

    // Scrollbars: transparent track, muted thumb that darkens on hover.
    colors.scrollbar = Some(SharedString::from("#00000000")); // transparent
    colors.scrollbar_thumb = Some(hex(Token::MutedForeground));
    colors.scrollbar_thumb_hover = Some(hex(Token::Accent));

    // Radius and fonts follow the source's defaults.
    let radius = if palette.radius < 1.0 {
        10.0
    } else {
        palette.radius
    };
    let mut config = ThemeConfig::default();
    config.is_default = false;
    config.name = SharedString::from("default");
    config.mode = if palette.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    config.font_size = None;
    config.font_family = Some(SharedString::from("SANS"));
    config.mono_font_family = Some(SharedString::from("MONO"));
    config.mono_font_size = None;
    config.radius = Some(radius as usize);
    config.radius_lg = Some(radius as usize);
    config.window_radius = Some(0);
    config.shadow = Some(false);
    config.colors = colors;

    // Install the config and switch mode in one step.
    Theme::update(cx, |theme| theme.apply_config(&Rc::new(config)));
}

/// Applies the corner radius on its own, so the picker's radius works with the Application
/// look (which has no palette to carry it). `None` keeps whatever radius is already in force.
fn apply_radius(radius: Option<u8>, cx: &mut App) {
    let Some(radius) = radius else {
        return;
    };
    let radius = px(f32::from(radius));
    Theme::update(cx, |theme| {
        theme.radius = radius;
        theme.radius_lg = radius;
    });
}

/// Solid, high-contrast colors: black surfaces, white text, a visible border on every control,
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

/// Recolors the accent: primary controls, links and selection. The focus ring follows the
/// accent too, unless high contrast is on, where the ring keeps its own bright color.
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

/// Black or white text on the status colors, whichever reads better. The kit's own text colors
/// for them are tints of the same hue, which cannot be read on a filled tag.
fn apply_status_text(cx: &mut App) {
    fn text_on(fill: Hsla) -> Hsla {
        let fill = gpui_kit::Rgba::from(fill);
        let byte = |part: f32| (part * 255.0).round() as u8;
        if relative_luminance(byte(fill.r), byte(fill.g), byte(fill.b)) > 0.45 {
            rgb(0x000000).into()
        } else {
            rgb(0xffffff).into()
        }
    }
    Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        colors.success_foreground = text_on(colors.success);
        colors.warning_foreground = text_on(colors.warning);
        colors.danger_foreground = text_on(colors.danger);
        colors.info_foreground = text_on(colors.info);
    });
}

/// Perceived brightness from 0 (black) to 1 (white), used to pick black or white text.
fn relative_luminance(r: u8, g: u8, b: u8) -> f32 {
    (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) / 255.0
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
