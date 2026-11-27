//! Treemap colours. Folders take a colour from their sibling slot; files take one from their
//! extension, so every `.rs` tile reads the same wherever it sits. The palette is a preset
//! or a custom list, chosen once per process from the environment.

use std::sync::OnceLock;

use gpui_kit::*;

/// The colours the treemap draws with. An empty `swatches` means the built-in spectrum.
pub struct Scheme {
    swatches: Vec<Hsla>,
}

static SCHEME: OnceLock<Scheme> = OnceLock::new();

/// The active scheme. `HMSTD_TREEMAP_COLORS` (a comma list of hex colours) wins over
/// `HMSTD_TREEMAP_PALETTE` (a preset name); with neither, the spectrum is used.
pub fn scheme() -> &'static Scheme {
    SCHEME.get_or_init(|| {
        let custom = std::env::var("HMSTD_TREEMAP_COLORS").ok();
        let preset = std::env::var("HMSTD_TREEMAP_PALETTE").ok();
        let swatches = custom
            .as_deref()
            .and_then(parse_hex_list)
            .or_else(|| preset.as_deref().and_then(preset_swatches))
            .unwrap_or_default();
        Scheme { swatches }
    })
}

/// Preset swatches by name. `None` for an unknown name, which falls back to the spectrum.
pub fn preset_swatches(name: &str) -> Option<Vec<Hsla>> {
    let hex: &[u32] = match name.trim().to_ascii_lowercase().as_str() {
        "spectrum" | "default" => return Some(Vec::new()),
        // Okabe-Ito: distinguishable under the common forms of colour blindness.
        "colorblind" | "okabe-ito" => &[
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
/// the list is empty, so a typo never leaves the treemap without colours.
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

/// The extension of a file name, lowercase-free: `"a.RS"` gives `"RS"`. Dotfiles such as
/// `.gitignore` have none, and neither do names ending in a dot.
pub fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => &name[dot + 1..],
        _ => "",
    }
}

/// Stable 32-bit FNV-1a over the ASCII-lowercased bytes, so `RS` and `rs` share a colour.
pub fn stable_hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0193)
    })
}

/// The colour of the folder group at sibling `index`.
pub fn folder_color(scheme: &Scheme, index: usize) -> Hsla {
    if scheme.swatches.is_empty() {
        // Golden-angle steps keep neighbouring folders far apart in hue.
        hsla((index as f32 * 0.618_034) % 1.0, 0.55, 0.55, 1.0)
    } else {
        scheme.swatches[index % scheme.swatches.len()]
    }
}

/// The colour of a file, chosen by its extension. Files with no extension share one colour.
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
    use super::{extension, parse_hex_list, preset_swatches, stable_hash};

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
        assert!(preset_swatches("neon").is_none());
    }
}
