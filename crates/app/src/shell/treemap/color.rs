//! Treemap colors. Folders take a color from their sibling slot; files take one from their
//! extension, so every `.rs` tile reads the same wherever it sits. Kinds take their own color,
//! which the user can override in Settings. The palette and overrides come from config.json;
//! `HMSTD_TREEMAP_COLORS` and `HMSTD_TREEMAP_PALETTE` override them for one run.

use gpui_kit::*;
use timberstat_core::config::{TreemapColors, parse_hex_color};

use crate::kinds::Kind;

/// The colors the treemap draws with.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    /// Folder swatches. Empty means the built-in spectrum.
    swatches: Vec<Hsla>,
    /// Kind colors the user chose. Kinds not listed use [`default_kind_color`].
    kinds: Vec<(Kind, Hsla)>,
}

/// The palette presets the Settings page offers, as `(id, label)`. `spectrum` is the default.
pub const PRESETS: [(&str, &str); 4] = [
    ("spectrum", "Spectrum"),
    ("colorblind", "Colorblind-safe"),
    ("muted", "Muted"),
    ("warm", "Warm"),
];

/// The id that means "use the folder swatches the user typed".
pub const CUSTOM_PALETTE: &str = "custom";

impl Scheme {
    /// Builds the scheme from the user's saved colors, then applies any one-run environment
    /// override: `HMSTD_TREEMAP_COLORS` (a hex list) wins over `HMSTD_TREEMAP_PALETTE` (a name).
    pub fn from_config(colors: &TreemapColors) -> Self {
        let env_colors = std::env::var("HMSTD_TREEMAP_COLORS").ok();
        let env_palette = std::env::var("HMSTD_TREEMAP_PALETTE").ok();
        Self::resolve(colors, env_colors.as_deref(), env_palette.as_deref())
    }

    /// [`Scheme::from_config`] with the environment passed in, so tests need no global state.
    pub fn resolve(
        colors: &TreemapColors,
        env_colors: Option<&str>,
        env_palette: Option<&str>,
    ) -> Self {
        let swatches = if let Some(list) = env_colors.and_then(parse_hex_list) {
            list
        } else if let Some(name) = env_palette {
            palette_swatches(name, &colors.custom)
        } else {
            palette_swatches(
                colors.palette.as_deref().unwrap_or("spectrum"),
                &colors.custom,
            )
        };
        let kinds = colors
            .kinds
            .iter()
            .filter_map(|(id, hex)| {
                let kind = Kind::from_id(id)?;
                let (r, g, b) = parse_hex_color(hex)?;
                Some((kind, rgb_to_hsla(r, g, b)))
            })
            .collect();
        Self { swatches, kinds }
    }

    /// The color of a kind: the user's override, or the default.
    pub fn kind(&self, kind: Kind) -> Hsla {
        self.kinds
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, color)| *color)
            .unwrap_or_else(|| default_kind_color(kind))
    }

    /// Whether the user has overridden this kind's color.
    #[cfg(test)]
    pub fn kind_is_overridden(&self, kind: Kind) -> bool {
        self.kinds.iter().any(|(k, _)| *k == kind)
    }
}

/// The default color of a kind, from its hue and saturation.
pub fn default_kind_color(kind: Kind) -> Hsla {
    let (hue, saturation) = kind.hue_sat();
    hsla(hue, saturation, 0.55, 1.0)
}

/// Swatches for a palette name. `custom` uses the typed list, and an unknown name falls back
/// to the spectrum (no swatches).
pub fn palette_swatches(name: &str, custom: &[String]) -> Vec<Hsla> {
    if name == CUSTOM_PALETTE {
        return parse_hex_list(&custom.join(",")).unwrap_or_default();
    }
    preset_swatches(name).unwrap_or_default()
}

/// Preset swatches by name. `None` for an unknown name.
pub fn preset_swatches(name: &str) -> Option<Vec<Hsla>> {
    let hex: &[u32] = match name.trim().to_ascii_lowercase().as_str() {
        "spectrum" | "default" => return Some(Vec::new()),
        // Okabe-Ito: distinguishable under the common forms of color blindness.
        "colorblind" | "colorblind-safe" | "okabe-ito" => &[
            0xE69F00, 0x56B4E9, 0x009E73, 0xF0E442, 0x0072B2, 0xD55E00, 0xCC79A7,
        ],
        "muted" => &[
            0x6D8BA0, 0xA3836B, 0x7E9C7A, 0x9C7A9E, 0xB5A36A, 0x6F8F8F, 0x8F6F6F, 0x7F7FA0,
        ],
        "warm" => &[
            0xE4572E, 0xF3A712, 0xA8C686, 0x669BBC, 0xC05299, 0x7A3E9D, 0xF6CD61, 0x3C6E71,
        ],
        _ => return None,
    };
    Some(hex.iter().map(|&value| rgb(value).into()).collect())
}

/// Parses `ff8800, 00aaff` (a leading `#` is allowed). `None` when any entry is not hex or
/// the list is empty, so a typo never leaves the treemap without colors.
pub fn parse_hex_list(text: &str) -> Option<Vec<Hsla>> {
    let mut out = Vec::new();
    for item in text.split(',') {
        let item = item.trim().trim_start_matches('#');
        if item.len() != 6 {
            return None;
        }
        let value = u32::from_str_radix(item, 16).ok()?;
        out.push(rgb(value).into());
    }
    (!out.is_empty()).then_some(out)
}

fn rgb_to_hsla(r: u8, g: u8, b: u8) -> Hsla {
    rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)).into()
}

/// The 8-bit red, green and blue of a color. Alpha is ignored.
pub fn channels(color: Hsla) -> (u8, u8, u8) {
    let rgba: Rgba = color.into();
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    (channel(rgba.r), channel(rgba.g), channel(rgba.b))
}

/// A color as `#rrggbb`, the form the config stores.
pub fn hex_of(color: Hsla) -> String {
    let (r, g, b) = channels(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The color of a `#RRGGBB` text. `None` for anything else.
pub fn hsla_from_hex(text: &str) -> Option<Hsla> {
    let (r, g, b) = parse_hex_color(text)?;
    Some(rgb_to_hsla(r, g, b))
}

/// The extension of a file name, lowercase-free: `"a.RS"` gives `"RS"`. Dotfiles such as
/// `.gitignore` have none, and neither do names ending in a dot.
pub fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => &name[dot + 1..],
        _ => "",
    }
}

/// Stable 32-bit FNV-1a over the ASCII-lowercased bytes, so `RS` and `rs` share a color.
pub fn stable_hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    })
}

/// The color of the folder group at sibling `index`.
pub fn folder_color(scheme: &Scheme, index: usize) -> Hsla {
    if scheme.swatches.is_empty() {
        // Golden-angle steps keep neighboring folders far apart in hue.
        hsla((index as f32 * 0.618_034) % 1.0, 0.55, 0.55, 1.0)
    } else {
        scheme.swatches[index % scheme.swatches.len()]
    }
}

/// The color of a file, chosen by its extension. Files with no extension share one color.
pub fn file_color(scheme: &Scheme, name: &str) -> Hsla {
    let hash = stable_hash(extension(name));
    if scheme.swatches.is_empty() {
        hsla(hash as f32 / u32::MAX as f32, 0.45, 0.6, 1.0)
    } else {
        scheme.swatches[hash as usize % scheme.swatches.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CUSTOM_PALETTE, Scheme, default_kind_color, extension, parse_hex_list, preset_swatches,
        stable_hash,
    };
    use crate::kinds::Kind;
    use timberstat_core::config::TreemapColors;

    #[test]
    fn extension_is_the_text_after_the_last_dot() {
        assert_eq!(extension("main.rs"), "rs");
        assert_eq!(extension("archive.tar.gz"), "gz");
        assert_eq!(extension(".gitignore"), "");
        assert_eq!(extension("README"), "");
        assert_eq!(extension("trailing."), "");
    }

    #[test]
    fn hash_ignores_ascii_case() {
        assert_eq!(stable_hash("RS"), stable_hash("rs"));
        assert_ne!(stable_hash("rs"), stable_hash("md"));
    }

    #[test]
    fn hex_list_parses_or_rejects_whole() {
        assert_eq!(parse_hex_list("ff0000, #00ff00").map(|v| v.len()), Some(2));
        assert!(parse_hex_list("ff0000, zz0000").is_none());
        assert!(parse_hex_list("fff").is_none());
        assert!(parse_hex_list("").is_none());
    }

    #[test]
    fn presets_resolve_by_name() {
        assert_eq!(preset_swatches("spectrum").map(|v| v.len()), Some(0));
        assert_eq!(preset_swatches("Colorblind").map(|v| v.len()), Some(7));
        assert_eq!(preset_swatches("colorblind-safe").map(|v| v.len()), Some(7));
        assert!(preset_swatches("neon").is_none());
    }

    #[test]
    fn hex_text_round_trips_through_a_color() {
        for text in ["#ff8800", "#000000", "#ffffff", "#1e90ff"] {
            let color = super::hsla_from_hex(text).expect("valid hex");
            assert_eq!(super::hex_of(color), text);
        }
        assert!(super::hsla_from_hex("#12345").is_none());
    }

    #[test]
    fn every_default_kind_color_survives_the_picker_round_trip() {
        for kind in Kind::ALL {
            let hex = super::hex_of(default_kind_color(kind));
            let back = super::hsla_from_hex(&hex).expect("picker writes valid hex");
            assert_eq!(super::hex_of(back), hex, "{kind:?}");
        }
    }

    #[test]
    fn default_config_gives_the_spectrum_and_default_kind_colors() {
        let scheme = Scheme::resolve(&TreemapColors::default(), None, None);
        assert!(scheme.swatches.is_empty());
        assert!(!scheme.kind_is_overridden(Kind::Cache));
        assert_eq!(scheme.kind(Kind::Cache), default_kind_color(Kind::Cache));
    }

    #[test]
    fn a_saved_preset_and_custom_swatches_apply() {
        let warm = TreemapColors {
            palette: Some("warm".into()),
            ..TreemapColors::default()
        };
        assert_eq!(Scheme::resolve(&warm, None, None).swatches.len(), 8);

        let custom = TreemapColors {
            palette: Some(CUSTOM_PALETTE.into()),
            custom: vec!["#112233".into(), "#445566".into(), "#778899".into()],
            ..TreemapColors::default()
        };
        assert_eq!(Scheme::resolve(&custom, None, None).swatches.len(), 3);
    }

    #[test]
    fn a_broken_custom_list_falls_back_to_the_spectrum() {
        let broken = TreemapColors {
            palette: Some(CUSTOM_PALETTE.into()),
            custom: vec!["#112233".into(), "nope".into()],
            ..TreemapColors::default()
        };
        assert!(Scheme::resolve(&broken, None, None).swatches.is_empty());
    }

    #[test]
    fn environment_overrides_the_saved_palette_for_one_run() {
        let saved = TreemapColors {
            palette: Some("warm".into()),
            ..TreemapColors::default()
        };
        let by_name = Scheme::resolve(&saved, None, Some("muted"));
        assert_eq!(by_name.swatches.len(), 8);
        let by_list = Scheme::resolve(&saved, Some("ff0000,00ff00"), Some("muted"));
        assert_eq!(by_list.swatches.len(), 2);
    }

    #[test]
    fn kind_overrides_apply_and_bad_entries_are_ignored() {
        let mut colors = TreemapColors::default();
        colors.kinds.insert("cache".into(), "#ff0000".into());
        colors.kinds.insert("cache_typo".into(), "#00ff00".into());
        colors.kinds.insert("images".into(), "not-a-color".into());
        let scheme = Scheme::resolve(&colors, None, None);

        assert!(scheme.kind_is_overridden(Kind::Cache));
        assert_eq!(scheme.kind(Kind::Cache), super::rgb_to_hsla(0xff, 0, 0));
        assert!(!scheme.kind_is_overridden(Kind::Images));
        assert_eq!(scheme.kinds.len(), 1);
    }
}
