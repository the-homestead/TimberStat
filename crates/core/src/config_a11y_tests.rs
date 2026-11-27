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
fn accent_rgb_reads_a_valid_hex_colour_and_ignores_others() {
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
