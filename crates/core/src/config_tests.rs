use super::*;
use std::collections::HashMap;

fn temp_path(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("nested").join(CONFIG_FILE_NAME)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn no_env() -> Option<Environment> {
    Some(env_source(HashMap::new()))
}

#[test]
fn legacy_config_is_copied_once_and_left_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("old").join(CONFIG_FILE_NAME);
    let new = dir.path().join("new").join(CONFIG_FILE_NAME);
    write(&legacy, "{\"theme\":\"dark\"}");

    assert!(adopt_legacy_config(&legacy, &new).unwrap());
    assert_eq!(fs::read_to_string(&new).unwrap(), "{\"theme\":\"dark\"}");
    assert!(legacy.is_file());

    // A config that already exists is never replaced.
    write(&legacy, "{\"theme\":\"light\"}");
    assert!(!adopt_legacy_config(&legacy, &new).unwrap());
    assert_eq!(fs::read_to_string(&new).unwrap(), "{\"theme\":\"dark\"}");
}

#[test]
fn nothing_to_adopt_without_a_legacy_file() {
    let dir = tempfile::tempdir().unwrap();
    let new = dir.path().join(CONFIG_FILE_NAME);
    assert!(!adopt_legacy_config(&dir.path().join("missing.json"), &new).unwrap());
    assert!(!new.exists());
}

#[test]
fn defaults_use_current_schema_and_system_theme() {
    let config = AppConfig::default();
    assert_eq!(config.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(config.theme, ThemePreference::System);
}

#[test]
fn missing_file_yields_defaults_without_creating_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert_eq!(layered_load(&path, no_env()).unwrap(), AppConfig::default());
    assert!(!path.exists());
}

#[test]
fn save_then_load_round_trips_every_theme() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    for theme in [
        ThemePreference::System,
        ThemePreference::Light,
        ThemePreference::Dark,
    ] {
        let config = AppConfig {
            schema_version: CURRENT_SCHEMA_VERSION,
            theme,
            ui_scale: DEFAULT_UI_SCALE,
            workspace: None,
            treemap_colors: Default::default(),
            tour_seen: false,
            keep_last_scan: false,
            preferred_handler: None,
            drive_modes: Default::default(),
            sunburst_rings: DEFAULT_VIEW_DEPTH,
            treemap_depth: DEFAULT_VIEW_DEPTH,
            relayout: Default::default(),
            exclude_extensions: Vec::new(),
            exclude_paths: Vec::new(),
            accent_color: None,
            theme_family: None,
            theme_accent: None,
            theme_primary: None,
            theme_radius: None,
            shortcuts: Default::default(),
            saved_searches: Vec::new(),
            search_history: Vec::new(),
            bookmarks: Vec::new(),
            recent_locations: Vec::new(),
            reduced_motion: false,
            debug_logging: false,
            exclude_folder_names: Vec::new(),
            scan_threads: 0,
            scan_skip_hidden: false,
            scan_track_hardlinks: true,
            scan_skip_common_folders: true,
            color_mode: ColorMode::Kind,
            treemap_legend: LegendPosition::Footer,
            delete_card_corner: CardCorner::BottomRight,
            tree_column_widths: default_tree_column_widths(),
            tree_column_visibility: default_tree_column_visibility(),
        };
        save_to(&path, &config).unwrap();
        assert_eq!(layered_load(&path, no_env()).unwrap(), config);
    }
}

#[test]
fn workspace_layout_round_trips_and_keeps_the_theme() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    store_theme_preference(&path, ThemePreference::Dark).unwrap();
    let mut layout = WorkspaceLayout::default();
    layout.hide(crate::workspace::WidgetKind::Pie);
    store_workspace_layout(&path, &layout).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.theme, ThemePreference::Dark);
    assert_eq!(loaded.workspace, Some(layout));
}

#[test]
fn save_replaces_existing_file_and_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    save_to(&path, &AppConfig::default()).unwrap();
    let dark = AppConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        theme: ThemePreference::Dark,
        ui_scale: DEFAULT_UI_SCALE,
        workspace: None,
        treemap_colors: Default::default(),
        tour_seen: false,
        keep_last_scan: false,
        preferred_handler: None,
        drive_modes: Default::default(),
        sunburst_rings: DEFAULT_VIEW_DEPTH,
        treemap_depth: DEFAULT_VIEW_DEPTH,
        relayout: Default::default(),
        exclude_extensions: Vec::new(),
        exclude_paths: Vec::new(),
        accent_color: None,
        theme_family: None,
        theme_accent: None,
        theme_primary: None,
        theme_radius: None,
        shortcuts: Default::default(),
        saved_searches: Vec::new(),
        search_history: Vec::new(),
        bookmarks: Vec::new(),
        recent_locations: Vec::new(),
        reduced_motion: false,
        debug_logging: false,
        exclude_folder_names: Vec::new(),
        scan_threads: 0,
        scan_skip_hidden: false,
        scan_track_hardlinks: true,
        scan_skip_common_folders: true,
        color_mode: ColorMode::Kind,
        treemap_legend: LegendPosition::Footer,
        delete_card_corner: CardCorner::BottomRight,
        tree_column_widths: default_tree_column_widths(),
        tree_column_visibility: default_tree_column_visibility(),
    };
    save_to(&path, &dark).unwrap();
    assert_eq!(layered_load(&path, no_env()).unwrap(), dark);
    assert!(!path.with_extension("json.tmp").exists());
}

#[test]
fn unknown_fields_are_tolerated_within_the_same_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(
        &path,
        r#"{"schema_version":1,"theme":"dark","future_setting":42}"#,
    );
    assert_eq!(
        layered_load(&path, no_env()).unwrap().theme,
        ThemePreference::Dark
    );
}

#[test]
fn missing_theme_field_defaults_to_system() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(&path, r#"{"schema_version":1}"#);
    assert_eq!(
        layered_load(&path, no_env()).unwrap().theme,
        ThemePreference::System
    );
}

#[test]
fn corrupt_file_is_rejected_and_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(&path, "{ not json");
    assert!(matches!(
        layered_load(&path, no_env()),
        Err(ConfigError::Load(_))
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
}

#[test]
fn unsupported_version_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(&path, r#"{"schema_version":99,"theme":"light"}"#);
    match layered_load(&path, no_env()) {
        Err(ConfigError::UnsupportedVersion { found, supported }) => {
            assert_eq!(found, 99);
            assert_eq!(supported, CURRENT_SCHEMA_VERSION);
        }
        other => panic!("expected UnsupportedVersion, got {other:?}"),
    }
}

#[test]
fn unknown_theme_value_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(&path, r#"{"schema_version":1,"theme":"neon"}"#);
    assert!(matches!(
        layered_load(&path, no_env()),
        Err(ConfigError::Load(_))
    ));
}

#[test]
fn environment_overrides_file_for_the_run_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(&path, r#"{"schema_version":1,"theme":"light"}"#);
    let mut vars = HashMap::new();
    vars.insert("HMSTD_THEME".to_string(), "dark".to_string());
    let config = layered_load(&path, Some(env_source(vars))).unwrap();
    assert_eq!(config.theme, ThemePreference::Dark);
    assert_eq!(
        layered_load(&path, no_env()).unwrap().theme,
        ThemePreference::Light
    );
}

#[test]
fn relayout_defaults_to_per_folder_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert_eq!(
        layered_load(&path, no_env()).unwrap().relayout,
        RelayoutMode::PerFolder
    );
    store_relayout(&path, RelayoutMode::PerSnapshot).unwrap();
    assert_eq!(
        layered_load(&path, no_env()).unwrap().relayout,
        RelayoutMode::PerSnapshot
    );
}

#[test]
fn relayout_environment_override_is_for_the_run_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    let mut vars = HashMap::new();
    vars.insert("HMSTD_RELAYOUT".to_string(), "per_snapshot".to_string());
    let config = layered_load(&path, Some(env_source(vars))).unwrap();
    assert_eq!(config.relayout, RelayoutMode::PerSnapshot);
    assert_eq!(
        layered_load(&path, no_env()).unwrap().relayout,
        RelayoutMode::PerFolder
    );
}

#[test]
fn store_theme_preference_updates_only_theme_and_never_persists_env() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    store_theme_preference(&path, ThemePreference::Light).unwrap();
    assert_eq!(
        layered_load(&path, no_env()).unwrap().theme,
        ThemePreference::Light
    );
    store_theme_preference(&path, ThemePreference::Dark).unwrap();
    let config = layered_load(&path, no_env()).unwrap();
    assert_eq!(config.theme, ThemePreference::Dark);
    assert_eq!(config.schema_version, CURRENT_SCHEMA_VERSION);
}

#[test]
fn searches_round_trip_and_history_stays_short_and_unique() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    let mut history = Vec::new();
    for index in 0..30 {
        push_history(&mut history, &format!("q{index}"));
    }
    push_history(&mut history, "q5");
    push_history(&mut history, "   ");
    assert_eq!(history.len(), SEARCH_HISTORY_MAX);
    assert_eq!(history[0], "q5");
    assert_eq!(history.iter().filter(|q| *q == "q5").count(), 1);

    let saved = vec![SavedSearch {
        name: "Big ISOs".into(),
        query: "ext:iso size:>1gb".into(),
    }];
    store_searches(&path, saved.clone(), history.clone()).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.saved_searches, saved);
    assert_eq!(loaded.search_history, history);
}

#[test]
fn places_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    let bookmarks = vec![PathBuf::from("C:/Games")];
    let recent = vec![PathBuf::from("D:/"), PathBuf::from("C:/Users")];
    store_places(&path, bookmarks.clone(), recent.clone()).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.bookmarks, bookmarks);
    assert_eq!(loaded.recent_locations, recent);
}

#[test]
fn the_tour_is_due_only_until_it_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert!(!layered_load(&path, no_env()).unwrap().tour_seen);
    // Saving something else first does not count as having seen the tour.
    store_reduced_motion(&path, true).unwrap();
    assert!(!layered_load(&path, no_env()).unwrap().tour_seen);
    store_tour_seen(&path).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert!(loaded.tour_seen);
    assert!(loaded.reduced_motion);
}

#[test]
fn a_config_file_from_before_the_tour_loads_and_counts_as_seen() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    write(&path, r#"{"schema_version":1,"bookmarks":["C:/Games"]}"#);
    let loaded = layered_load(&path, no_env()).unwrap();
    assert!(loaded.tour_seen);
    assert_eq!(loaded.bookmarks, vec![PathBuf::from("C:/Games")]);
}

#[test]
fn reduced_motion_defaults_off_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert!(!layered_load(&path, no_env()).unwrap().reduced_motion);
    store_reduced_motion(&path, true).unwrap();
    assert!(layered_load(&path, no_env()).unwrap().reduced_motion);
}

#[test]
fn color_mode_cycles_and_round_trips() {
    assert_eq!(ColorMode::Kind.next(), ColorMode::Age);
    assert_eq!(ColorMode::Folder.next(), ColorMode::Kind);
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert_eq!(
        layered_load(&path, no_env()).unwrap().color_mode,
        ColorMode::Kind
    );
    store_color_mode(&path, ColorMode::Age).unwrap();
    assert_eq!(
        layered_load(&path, no_env()).unwrap().color_mode,
        ColorMode::Age
    );
}

#[test]
fn tree_column_widths_default_and_round_trip_without_touching_theme() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert_eq!(
        layered_load(&path, no_env()).unwrap().tree_column_widths,
        DEFAULT_TREE_COLUMN_WIDTHS
    );

    store_theme_preference(&path, ThemePreference::Dark).unwrap();
    let widths = vec![84.0, 96.0, 104.0, 68.0, 132.0, 72.0];
    store_tree_column_widths(&path, &widths).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.tree_column_widths, widths);
    assert_eq!(loaded.theme, ThemePreference::Dark);
}

#[test]
fn tree_column_visibility_defaults_shown_and_round_trips_without_touching_widths() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert_eq!(
        layered_load(&path, no_env())
            .unwrap()
            .tree_column_visibility,
        DEFAULT_TREE_COLUMN_VISIBILITY
    );

    let widths = vec![84.0, 96.0, 104.0, 68.0, 132.0, 72.0];
    store_tree_column_widths(&path, &widths).unwrap();
    store_theme_preference(&path, ThemePreference::Dark).unwrap();
    let visibility = vec![true, false, true, false, true, true];
    store_tree_column_visibility(&path, &visibility).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.tree_column_visibility, visibility);
    assert_eq!(loaded.tree_column_widths, widths);
    assert_eq!(loaded.theme, ThemePreference::Dark);
}

#[test]
fn accent_and_view_depths_round_trip_without_touching_other_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    store_theme_preference(&path, ThemePreference::Dark).unwrap();
    store_accent_color(&path, Some((0x12, 0xab, 0x34))).unwrap();
    store_view_depths(&path, 99, 0).unwrap();

    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.accent_color.as_deref(), Some("#12ab34"));
    assert_eq!(loaded.sunburst_rings, crate::view_depth::MAX_VIEW_DEPTH);
    assert_eq!(loaded.treemap_depth, 1);
    assert_eq!(loaded.theme, ThemePreference::Dark);

    store_accent_color(&path, None).unwrap();
    assert_eq!(layered_load(&path, no_env()).unwrap().accent_color, None);
}

#[test]
fn debug_logging_defaults_off_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    assert!(!layered_load(&path, no_env()).unwrap().debug_logging);
    store_debug_logging(&path, true).unwrap();
    assert!(layered_load(&path, no_env()).unwrap().debug_logging);
    store_debug_logging(&path, false).unwrap();
    assert!(!layered_load(&path, no_env()).unwrap().debug_logging);
}

#[test]
fn scan_tuning_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = temp_path(&dir);
    let defaults = layered_load(&path, no_env()).unwrap();
    assert!(!defaults.scan_skip_hidden);
    assert!(defaults.scan_track_hardlinks);
    assert!(defaults.scan_skip_common_folders);
    assert_eq!(defaults.scan_threads, 0);
    store_scan_tuning(&path, vec!["node_modules".into()], 12, true, false, false).unwrap();
    let loaded = layered_load(&path, no_env()).unwrap();
    assert_eq!(loaded.exclude_folder_names, ["node_modules"]);
    assert_eq!(loaded.scan_threads, 12);
    assert!(loaded.scan_skip_hidden);
    assert!(!loaded.scan_track_hardlinks);
    assert!(!loaded.scan_skip_common_folders);
}

#[test]
fn legend_position_defaults_to_the_footer_cycles_and_round_trips() {
    assert_eq!(LegendPosition::Footer.next(), LegendPosition::Header);
    assert_eq!(LegendPosition::Hidden.next(), LegendPosition::Footer);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    assert_eq!(
        layered_load(&path, no_env()).unwrap().treemap_legend,
        LegendPosition::Footer
    );
    store_treemap_legend(&path, LegendPosition::Hidden).unwrap();
    assert_eq!(
        layered_load(&path, no_env()).unwrap().treemap_legend,
        LegendPosition::Hidden
    );
}

#[test]
fn delete_card_corner_defaults_to_bottom_right_cycles_and_round_trips() {
    assert_eq!(CardCorner::BottomRight.next(), CardCorner::BottomLeft);
    assert_eq!(CardCorner::TopRight.next(), CardCorner::BottomRight);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    assert_eq!(
        layered_load(&path, no_env()).unwrap().delete_card_corner,
        CardCorner::BottomRight
    );
    store_delete_card_corner(&path, CardCorner::TopLeft).unwrap();
    assert_eq!(
        layered_load(&path, no_env()).unwrap().delete_card_corner,
        CardCorner::TopLeft
    );
}
