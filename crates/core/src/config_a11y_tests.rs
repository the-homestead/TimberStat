use super::*;

#[test]
fn high_contrast_theme_round_trips_as_snake_case() {
    let config: AppConfig =
        serde_json::from_str(r#"{"schema_version":1,"theme":"high_contrast"}"#).unwrap();
    assert_eq!(config.theme, ThemePreference::HighContrast);
    let text = serde_json::to_string(&config).unwrap();
    assert!(text.contains(r#""theme":"high_contrast""#), "{text}");
}

#[test]
fn accent_and_shortcuts_default_to_absent() {
    let config: AppConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
    assert_eq!(config.accent_color, None);
    assert!(config.shortcuts.is_empty());
    assert_eq!(config.accent_rgb(), None);
}

#[test]
fn accent_rgb_reads_a_valid_hex_color_and_ignores_others() {
    let mut config = AppConfig {
        accent_color: Some("#1E90ff".into()),
        ..AppConfig::default()
    };
    assert_eq!(config.accent_rgb(), Some((0x1e, 0x90, 0xff)));
    for bad in ["", "#12345", "#1234567", "#zzzzzz", "red", "#12 456"] {
        config.accent_color = Some(bad.into());
        assert_eq!(config.accent_rgb(), None, "{bad:?} must be ignored");
    }
}

#[test]
fn shortcuts_load_from_the_config_file() {
    let config: AppConfig = serde_json::from_str(
        r#"{"schema_version":1,"shortcuts":{"find_files":"ctrl-f","quit":""}}"#,
    )
    .unwrap();
    assert_eq!(
        config.shortcuts.get("find_files").map(String::as_str),
        Some("ctrl-f")
    );
    assert_eq!(config.shortcuts.get("quit").map(String::as_str), Some(""));
}

#[test]
fn treemap_colors_default_to_the_spectrum_with_no_overrides() {
    let config: AppConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
    assert_eq!(config.treemap_colors, TreemapColors::default());
    assert_eq!(config.treemap_colors.palette, None);
    assert!(config.treemap_colors.kinds.is_empty());
}

#[test]
fn treemap_colors_round_trip_through_json() {
    let mut colors = TreemapColors {
        palette: Some("custom".into()),
        custom: vec!["#112233".into(), "#445566".into()],
        ..TreemapColors::default()
    };
    colors.kinds.insert("cache".into(), "#ff8800".into());
    let config = AppConfig {
        treemap_colors: colors.clone(),
        ..AppConfig::default()
    };
    let text = serde_json::to_string(&config).unwrap();
    let back: AppConfig = serde_json::from_str(&text).unwrap();
    assert_eq!(back.treemap_colors, colors);
}

#[test]
fn kind_color_text_sets_normalizes_and_clears() {
    let mut colors = TreemapColors::default();
    assert!(colors.set_kind_from_text("cache", " #FF8800 "));
    assert_eq!(
        colors.kinds.get("cache").map(String::as_str),
        Some("#ff8800")
    );
    // Same value again changes nothing.
    assert!(!colors.set_kind_from_text("cache", "ff8800"));
    // Bad text is refused and the old color stays.
    assert!(!colors.set_kind_from_text("cache", "orange"));
    assert_eq!(
        colors.kinds.get("cache").map(String::as_str),
        Some("#ff8800")
    );
    // Empty text restores the default by removing the override.
    assert!(colors.set_kind_from_text("cache", "  "));
    assert!(colors.kinds.is_empty());
    assert!(!colors.set_kind_from_text("cache", ""));
}

#[test]
fn swatch_text_switches_to_custom_only_when_valid() {
    let mut colors = TreemapColors {
        palette: Some("warm".into()),
        ..TreemapColors::default()
    };
    assert!(colors.set_swatches_from_text("#AA0000, 00ff00"));
    assert_eq!(colors.custom, vec!["#aa0000", "#00ff00"]);
    assert_eq!(colors.palette.as_deref(), Some("custom"));
    assert_eq!(colors.swatches_text(), "#aa0000, #00ff00");

    // A broken entry changes nothing.
    assert!(!colors.set_swatches_from_text("#123456, nope"));
    assert_eq!(colors.custom.len(), 2);

    // An empty list keeps the palette as it is.
    let mut plain = TreemapColors {
        palette: Some("muted".into()),
        ..TreemapColors::default()
    };
    assert!(plain.set_swatches_from_text("  "));
    assert_eq!(plain.palette.as_deref(), Some("muted"));
    assert!(plain.custom.is_empty());
}

#[test]
fn keeping_the_last_scan_is_on_until_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    assert!(AppConfig::default().keep_last_scan);
    // A file written before the setting existed keeps the default.
    std::fs::write(&path, "{}").unwrap();
    assert!(load_from(&path).unwrap().keep_last_scan);

    store_keep_last_scan(&path, false).unwrap();
    assert!(!load_from(&path).unwrap().keep_last_scan);
}
