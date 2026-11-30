//! What the user picked in the theme picker, and the palette it resolves to.
//!
//! A [`ThemeSelection`] is deliberately small: a theme family (`ghibli`, `catppuccin-mocha`),
//! the accent or primary colour that recolours it, the user's own colour, and a corner radius.
//! [`ThemeSelection::resolve`] turns it into a [`Palette`], applying the same precedence as the
//! web's customizer: the user's own colour wins over a preset, which wins over the theme's own.

use crate::config::{AppConfig, ThemePreference};
use crate::theme_palette::{self, Palette, Token};

/// The corner radii the picker offers, in pixels.
pub const RADII: [u8; 5] = [0, 4, 8, 12, 16];

/// The theme the user picked. Every field is optional, so an untouched config keeps the
/// application's own look.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThemeSelection {
    /// A theme family id (`ghibli`) or `catppuccin-<flavour>`.
    pub family: Option<String>,
    /// A Catppuccin accent, such as `mauve`.
    pub accent: Option<String>,
    /// A primary-colour preset for shadcn families, such as `teal`.
    pub primary: Option<String>,
    /// The user's own primary colour as `0xRRGGBBAA`. Wins over `primary` and `accent`.
    pub custom_primary: Option<u32>,
    /// Corner radius in pixels. `None` keeps the theme's own.
    pub radius: Option<u8>,
}

/// A [`ThemeSelection`] resolved to concrete colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedTheme {
    pub palette: Palette,
    pub dark: bool,
}

impl ThemeSelection {
    /// Reads the selection from config. Unknown ids fall back to no theme, so a file written
    /// by a newer build still opens.
    pub fn from_config(config: &AppConfig) -> Self {
        let family = config
            .theme_family
            .as_deref()
            .filter(|family| theme_palette::is_known(family))
            .map(str::to_owned);
        Self {
            family,
            accent: config.theme_accent.clone(),
            primary: config.theme_primary.clone(),
            custom_primary: config.accent_rgb().map(|(r, g, b)| {
                (u32::from(r) << 24) | (u32::from(g) << 16) | (u32::from(b) << 8) | 0xff
            }),
            radius: config.theme_radius.filter(|radius| *radius <= 32),
        }
    }

    /// Writes the selection into config, leaving defaults unset.
    pub fn write_config(&self, config: &mut AppConfig) {
        config.theme_family = self.family.clone();
        config.theme_accent = self.accent.clone();
        config.theme_primary = self.primary.clone();
        config.theme_radius = self.radius;
        config.accent_color = self.custom_primary.map(theme_palette::to_hex);
    }

    /// Whether anything beyond the theme family is customized.
    pub fn is_customized(&self) -> bool {
        self.custom_primary.is_some() || self.radius.is_some()
    }

    /// Whether a Catppuccin flavour is selected.
    pub fn is_catppuccin(&self) -> bool {
        self.family
            .as_deref()
            .and_then(theme_palette::catppuccin)
            .is_some()
    }

    /// The colours to paint, or `None` when no theme family is picked.
    ///
    /// A Catppuccin flavour is light or dark by itself (Latte is the light one), as on the web;
    /// the mode only chooses between a shadcn family's palettes.
    pub fn resolve(&self, mode: ThemePreference, system_dark: bool) -> Option<ResolvedTheme> {
        let family = self.family.as_deref()?;
        let mut resolved = self.resolve_family(family, mode, system_dark)?;
        if let Some(primary) = self.custom_primary {
            let palette = &mut resolved.palette;
            palette.tokens[Token::Primary.index()] = primary;
            palette.tokens[Token::SidebarPrimary.index()] = primary;
            palette.tokens[Token::Ring.index()] = primary;
            let foreground = theme_palette::readable_on(primary);
            palette.tokens[Token::PrimaryForeground.index()] = foreground;
            palette.tokens[Token::SidebarPrimaryForeground.index()] = foreground;
        }
        if let Some(radius) = self.radius {
            resolved.palette.radius = f32::from(radius);
        }
        Some(resolved)
    }

    fn resolve_family(
        &self,
        family: &str,
        mode: ThemePreference,
        system_dark: bool,
    ) -> Option<ResolvedTheme> {
        if let Some(flavour) = theme_palette::catppuccin(family) {
            let mut palette = flavour.base;
            if let Some(accent) = self
                .accent
                .as_deref()
                .and_then(|accent| flavour.accents.iter().find(|(id, _)| *id == accent))
            {
                palette.tokens[Token::Primary.index()] = accent.1;
                palette.tokens[Token::SidebarPrimary.index()] = accent.1;
            }
            return Some(ResolvedTheme {
                palette,
                dark: flavour.id != "latte",
            });
        }

        let family = theme_palette::family(family)?;
        let dark = match mode {
            ThemePreference::Light => false,
            ThemePreference::Dark | ThemePreference::HighContrast => true,
            ThemePreference::System => system_dark,
        };
        let mut palette = if dark { family.dark } else { family.light };
        if let Some(primary) = self
            .primary
            .as_deref()
            .and_then(theme_palette::primary_override)
        {
            palette.tokens[Token::Primary.index()] = primary.primary;
            palette.tokens[Token::PrimaryForeground.index()] = primary.primary_foreground;
            palette.tokens[Token::Ring.index()] = primary.ring;
        }
        Some(ResolvedTheme { palette, dark })
    }
}

#[cfg(test)]
#[path = "theme_selection_tests.rs"]
mod tests;
