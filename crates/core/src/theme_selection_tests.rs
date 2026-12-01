use super::*;
use crate::config::AppConfig;
use crate::theme_palette::{self, Token};

fn selection(family: &str) -> ThemeSelection {
    ThemeSelection {
        family: Some(family.to_owned()),
        ..ThemeSelection::default()
    }
}

#[test]
fn no_family_keeps_the_application_look() {
    assert!(
        ThemeSelection::default()
            .resolve(ThemePreference::System, false)
            .is_none()
    );
}

#[test]
fn a_family_follows_the_mode() {
    let selection = selection("ghibli");
    let light = selection
        .resolve(ThemePreference::Light, true)
        .expect("light");
    assert!(!light.dark, "Light wins over a dark system");
    assert_eq!(
        light.palette,
        theme_palette::family("ghibli").unwrap().light
    );

    let dark = selection
        .resolve(ThemePreference::Dark, false)
        .expect("dark");
    assert!(dark.dark);
    assert_eq!(dark.palette, theme_palette::family("ghibli").unwrap().dark);

    let system = selection
        .resolve(ThemePreference::System, true)
        .expect("system");
    assert!(system.dark, "System follows the operating system");
}

#[test]
fn catppuccin_ignores_the_mode_and_takes_an_accent() {
    let mocha = theme_palette::catppuccin("mocha").unwrap();
    let selection = ThemeSelection {
        accent: Some("mauve".into()),
        ..selection("catppuccin-mocha")
    };
    let resolved = selection
        .resolve(ThemePreference::Light, false)
        .expect("mocha");
    assert!(resolved.dark, "mocha is dark whatever the mode");
    let mauve = mocha
        .accents
        .iter()
        .find(|(id, _)| *id == "mauve")
        .unwrap()
        .1;
    assert_eq!(resolved.palette.get(Token::Primary), mauve);
    assert_ne!(mauve, mocha.base.get(Token::Primary));
    assert!(selection.is_catppuccin());
}

#[test]
fn a_preset_replaces_the_primary_and_ring() {
    let teal = theme_palette::primary_override("teal").unwrap();
    let selection = ThemeSelection {
        primary: Some("teal".into()),
        ..selection("ghibli")
    };
    let palette = selection
        .resolve(ThemePreference::Light, false)
        .unwrap()
        .palette;
    assert_eq!(palette.get(Token::Primary), teal.primary);
    assert_eq!(palette.get(Token::Ring), teal.ring);
    assert_eq!(
        palette.get(Token::Background),
        theme_palette::family("ghibli")
            .unwrap()
            .light
            .get(Token::Background)
    );
}

#[test]
fn the_users_own_colour_wins_over_a_preset() {
    let selection = ThemeSelection {
        primary: Some("teal".into()),
        custom_primary: theme_palette::parse_hex("#ff8800"),
        radius: Some(0),
        ..selection("ghibli")
    };
    let resolved = selection.resolve(ThemePreference::Light, false).unwrap();
    assert_eq!(resolved.palette.get(Token::Primary), 0xff88_00ff);
    assert_eq!(resolved.palette.get(Token::Ring), 0xff88_00ff);
    assert_eq!(
        resolved.palette.get(Token::PrimaryForeground),
        0x0a0a_0aff,
        "orange is light, so its text is dark"
    );
    assert!(resolved.palette.radius.abs() < f32::EPSILON);
    assert!(selection.is_customized());
}

#[test]
fn an_unknown_family_falls_back_to_no_theme() {
    let config = AppConfig {
        theme_family: Some("from-a-newer-build".into()),
        theme_radius: Some(99),
        ..AppConfig::default()
    };
    let selection = ThemeSelection::from_config(&config);
    assert_eq!(selection.family, None);
    assert_eq!(selection.radius, None, "an out-of-range radius is dropped");
}

#[test]
fn the_selection_round_trips_through_config() {
    let selection = ThemeSelection {
        family: Some("catppuccin-latte".into()),
        accent: Some("peach".into()),
        primary: None,
        custom_primary: theme_palette::parse_hex("#12ab34"),
        radius: Some(4),
    };
    let mut config = AppConfig::default();
    selection.write_config(&mut config);
    assert_eq!(ThemeSelection::from_config(&config), selection);
}

#[test]
fn defaults_are_left_out_of_config() {
    let mut config = AppConfig::default();
    ThemeSelection::default().write_config(&mut config);
    assert_eq!(config, AppConfig::default());
}
