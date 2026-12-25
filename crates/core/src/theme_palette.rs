//! The color palettes the theme picker offers, generated from the web UI's CSS.
//!
//! A [`Palette`] is 25 color tokens as `0xRRGGBBAA` plus a corner radius in pixels. The
//! tokens are exactly the web's custom properties: the shadcn set (`--background`, `--primary`,
//! `--sidebar-*` …). [`FAMILIES`] holds the nine shadcn families
//! in light and dark, [`CATPPUCCIN`] the four flavours with their accents, and
//! [`PRIMARIES`] the primary-color overrides.
//!
//! The data lives in `theme_palette_data.rs`, written by
//! `tools/generate_theme_palettes.py`. Change a color on the web and run the script again.
//! [`EDITOR_FAMILIES`] adds editor color schemes such as Nord and Gruvbox; those are kept by hand
//! in `theme_palette_editors.rs`.

/// The color tokens a palette carries, in the order the generated file stores them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Background,
    Foreground,
    Card,
    CardForeground,
    Popover,
    PopoverForeground,
    Primary,
    PrimaryForeground,
    Secondary,
    SecondaryForeground,
    Muted,
    MutedForeground,
    Accent,
    AccentForeground,
    Destructive,
    Border,
    Input,
    Ring,
    Sidebar,
    SidebarForeground,
    SidebarPrimary,
    SidebarPrimaryForeground,
    SidebarAccent,
    SidebarAccentForeground,
    SidebarBorder,
}

impl Token {
    /// Every token, in storage order.
    pub const ALL: [Token; TOKEN_COUNT] = [
        Token::Background,
        Token::Foreground,
        Token::Card,
        Token::CardForeground,
        Token::Popover,
        Token::PopoverForeground,
        Token::Primary,
        Token::PrimaryForeground,
        Token::Secondary,
        Token::SecondaryForeground,
        Token::Muted,
        Token::MutedForeground,
        Token::Accent,
        Token::AccentForeground,
        Token::Destructive,
        Token::Border,
        Token::Input,
        Token::Ring,
        Token::Sidebar,
        Token::SidebarForeground,
        Token::SidebarPrimary,
        Token::SidebarPrimaryForeground,
        Token::SidebarAccent,
        Token::SidebarAccentForeground,
        Token::SidebarBorder,
    ];

    /// Where this token sits in a palette's array.
    pub const fn index(self) -> usize {
        match self {
            Token::Background => 0,
            Token::Foreground => 1,
            Token::Card => 2,
            Token::CardForeground => 3,
            Token::Popover => 4,
            Token::PopoverForeground => 5,
            Token::Primary => 6,
            Token::PrimaryForeground => 7,
            Token::Secondary => 8,
            Token::SecondaryForeground => 9,
            Token::Muted => 10,
            Token::MutedForeground => 11,
            Token::Accent => 12,
            Token::AccentForeground => 13,
            Token::Destructive => 14,
            Token::Border => 15,
            Token::Input => 16,
            Token::Ring => 17,
            Token::Sidebar => 18,
            Token::SidebarForeground => 19,
            Token::SidebarPrimary => 20,
            Token::SidebarPrimaryForeground => 21,
            Token::SidebarAccent => 22,
            Token::SidebarAccentForeground => 23,
            Token::SidebarBorder => 24,
        }
    }
}

/// How many color tokens a palette carries.
pub const TOKEN_COUNT: usize = 25;

/// One theme's colors and corner radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The color tokens, in [`Token`] order.
    pub tokens: [u32; TOKEN_COUNT],
    /// `--radius` in pixels.
    pub radius: f32,
}

impl Palette {
    /// The color token as `0xRRGGBBAA`.
    pub fn get(&self, token: Token) -> u32 {
        self.tokens[token.index()]
    }

    /// Whether the palette is dark: its background is dimmer than its text.
    pub fn is_dark(&self) -> bool {
        luminance(self.get(Token::Background)) < luminance(self.get(Token::Foreground))
    }
}

/// A shadcn theme family with its light and dark palettes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeFamily {
    pub id: &'static str,
    pub label: &'static str,
    pub light: Palette,
    pub dark: Palette,
}

/// A Catppuccin flavour: its base palette and the primary color of each accent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatppuccinFlavor {
    pub id: &'static str,
    pub label: &'static str,
    pub base: Palette,
    /// Accent id and the primary color it paints.
    pub accents: &'static [(&'static str, u32)],
}

/// A primary-color override from the theme customizer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrimaryOverride {
    pub id: &'static str,
    pub label: &'static str,
    pub primary: u32,
    pub primary_foreground: u32,
    pub ring: u32,
}

include!("theme_palette_data.rs");
include!("theme_palette_editors.rs");

/// The prefix a Catppuccin theme id carries, as in `catppuccin-mocha`.
const CATPPUCCIN_PREFIX: &str = "catppuccin-";

/// The family the app uses when none is chosen. It is the look the app has by default.
pub const DEFAULT_FAMILY: &str = "neutral";

/// Every family the picker offers: the generated ones, then the editor color schemes.
pub fn families() -> impl Iterator<Item = &'static ThemeFamily> {
    FAMILIES.iter().chain(EDITOR_FAMILIES)
}

/// The family `id` names, or `None` when it is not one.
pub fn family(id: &str) -> Option<&'static ThemeFamily> {
    families().find(|family| family.id == id)
}

/// The flavour `id` names. Accepts both `mocha` and `catppuccin-mocha`.
pub fn catppuccin(id: &str) -> Option<&'static CatppuccinFlavor> {
    let flavour = id.strip_prefix(CATPPUCCIN_PREFIX).unwrap_or(id);
    CATPPUCCIN
        .iter()
        .find(|flavour_entry| flavour_entry.id == flavour)
}

/// The id a flavour is stored under, such as `catppuccin-mocha`.
pub fn catppuccin_id(flavour: &CatppuccinFlavor) -> String {
    format!("{CATPPUCCIN_PREFIX}{}", flavour.id)
}

/// Whether `id` names any theme the picker offers.
pub fn is_known(id: &str) -> bool {
    family(id).is_some() || catppuccin(id).is_some()
}

/// The primary-color override `id` names, or `None` when it is not one.
pub fn primary_override(id: &str) -> Option<&'static PrimaryOverride> {
    PRIMARIES.iter().find(|primary| primary.id == id)
}

/// Parses `#rrggbb` (or `rrggbb`) into `0xRRGGBBAA`. Anything else is `None`.
pub fn parse_hex(value: &str) -> Option<u32> {
    let digits = value.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16)
        .ok()
        .map(|rgb| (rgb << 8) | 0xff)
}

/// `0xRRGGBBAA` as `#rrggbb`.
pub fn to_hex(token: u32) -> String {
    format!("#{:06x}", token >> 8)
}

/// Perceived brightness of a `0xRRGGBBAA` color, from 0 (black) to 1 (white).
fn luminance(token: u32) -> f32 {
    let channel = |shift: u32| f32::from(((token >> shift) & 0xff) as u8) / 255.0;
    (0.299 * channel(24) + 0.587 * channel(16) + 0.114 * channel(8)).clamp(0.0, 1.0)
}

/// Black or white, whichever reads better on `background` (WCAG relative luminance).
pub fn readable_on(background: u32) -> u32 {
    let linear = |shift: u32| {
        let value = f64::from(((background >> shift) & 0xff) as u8) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(24) + 0.7152 * linear(16) + 0.0722 * linear(8);
    if luminance > 0.179 {
        0x0a0a_0aff
    } else {
        0xffff_ffff
    }
}

#[cfg(test)]
#[path = "theme_palette_tests.rs"]
mod tests;
