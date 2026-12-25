use gpui_kit::TestAppContext;
use gpui_kit::component::ActiveTheme as _;
use timberstat_core::config::ThemePreference;
use timberstat_core::theme_selection::ThemeSelection;

use super::{apply_theme, current_selection};

#[test]
fn no_family_leaves_the_theme_alone() {
    assert!(
        ThemeSelection::default()
            .resolve(ThemePreference::Dark, true)
            .is_none()
    );
}

/// The radius has to apply to the Application look as well. It used to live only on the
/// palette, so with no family picked the picker changed nothing at all.
#[gpui_kit::test]
fn the_radius_applies_without_a_theme_family(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let selection = ThemeSelection {
        radius: Some(12),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Dark, &selection, None, cx));
    cx.read(|cx| {
        assert_eq!(f32::from(cx.theme().radius), 12.);
        assert_eq!(f32::from(cx.theme().radius_lg), 12.);
    });
}

#[gpui_kit::test]
fn the_radius_applies_with_a_theme_family(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let selection = ThemeSelection {
        family: Some("ghibli".into()),
        radius: Some(4),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Light, &selection, None, cx));
    cx.read(|cx| {
        assert_eq!(f32::from(cx.theme().radius), 4.);
    });
}

/// Zero is a real choice — square corners — and must survive the palette's own radius.
#[gpui_kit::test]
fn a_zero_radius_survives_a_theme_family(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let selection = ThemeSelection {
        family: Some("ghibli".into()),
        radius: Some(0),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Light, &selection, None, cx));
    cx.read(|cx| {
        assert_eq!(f32::from(cx.theme().radius), 0.);
    });
}

#[gpui_kit::test]
fn the_selection_is_remembered_for_the_picker(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let selection = ThemeSelection {
        family: Some("catppuccin-mocha".into()),
        accent: Some("mauve".into()),
        radius: Some(16),
        ..ThemeSelection::default()
    };
    cx.update(|cx| apply_theme(ThemePreference::Dark, &selection, None, cx));
    cx.read(|cx| {
        let current = current_selection(cx);
        assert_eq!(current.family.as_deref(), Some("catppuccin-mocha"));
        assert_eq!(current.accent.as_deref(), Some("mauve"));
        assert_eq!(current.radius, Some(16));
    });
}

/// Tags fill with the status color, so their text has to stand out from it in every theme.
#[gpui_kit::test]
fn status_text_stands_out_from_its_fill(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let ghibli = ThemeSelection {
        family: Some("ghibli".into()),
        ..ThemeSelection::default()
    };
    for selection in [ThemeSelection::default(), ghibli] {
        for preference in [
            ThemePreference::Light,
            ThemePreference::Dark,
            ThemePreference::HighContrast,
        ] {
            cx.update(|cx| apply_theme(preference, &selection, None, cx));
            cx.read(|cx| {
                let colors = &cx.theme().colors;
                for (fill, text) in [
                    (colors.success, colors.success_foreground),
                    (colors.warning, colors.warning_foreground),
                    (colors.danger, colors.danger_foreground),
                    (colors.info, colors.info_foreground),
                ] {
                    let light = |color| {
                        let c = gpui_kit::Rgba::from(color);
                        0.299 * c.r + 0.587 * c.g + 0.114 * c.b
                    };
                    let apart: f32 = light(fill) - light(text);
                    assert!(apart.abs() > 0.4, "{preference:?}: {fill:?} {text:?}");
                }
            });
        }
    }
}
