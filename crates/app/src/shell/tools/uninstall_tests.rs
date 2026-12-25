//! The uninstall window over made-up programs. Nothing here reads the real program list, runs an
//! uninstaller or removes a file.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use timberstat_uninstall::{
    Confidence, Hive, InstalledApp, Leftover, LeftoverKind, Source, Target,
};

use super::super::uninstall_view::{split_location, verdict};
use super::{Column, Filter, Listed, Mode, ProgramEntry, Stage, UninstallUi};
use crate::shell::Shell;
use crate::shell::render_tests::{new_shell, open, press, settle};

fn program(name: &str, kib: Option<u64>, date: Option<&str>) -> ProgramEntry {
    ProgramEntry::new(InstalledApp {
        name: name.into(),
        publisher: "Acme".into(),
        version: "1.0".into(),
        install_location: None,
        uninstall_command: Some("msiexec /X{0}".into()),
        quiet_uninstall_command: None,
        icon_source: None,
        estimated_size_kib: kib,
        install_date: date.map(Into::into),
        store_title: None,
        source: Source::Registry {
            hive: Hive::CurrentUser,
            key: format!(r"SOFTWARE\Test\{name}"),
        },
    })
}

fn store_app(package: &str) -> ProgramEntry {
    let mut app = program(package, None, None).app;
    app.source = Source::StoreApp {
        package_full_name: format!("{package}_1.0_x64__abc"),
    };
    ProgramEntry::new(app)
}

fn leftover(path: &str) -> Leftover {
    Leftover {
        kind: LeftoverKind::DataFolder,
        confidence: Confidence::Certain,
        target: Target::Path(PathBuf::from(path)),
        label: path.into(),
        size_bytes: 2048,
    }
}

/// Four programs: two sizes, an unknown one whose uninstaller is gone, and a Store app.
fn sample() -> UninstallUi {
    let mut broken = program("Alpha", Some(0), Some("3/4/2026"));
    broken.missing = Some("The uninstaller is missing.".into());
    let mut ui = UninstallUi::new();
    ui.programs = Some(Arc::new(vec![
        broken,
        program("Beta", Some(10), Some("20260301")),
        store_app("Contoso.PhotoEditor"),
        program("Zeta", Some(500), Some("20250101")),
    ]));
    ui
}

fn titles(ui: &UninstallUi) -> Vec<String> {
    let programs = ui.programs.as_ref().unwrap();
    ui.rows()
        .into_iter()
        .map(|at| programs[at].title.clone())
        .collect()
}

#[test]
fn the_list_sorts_by_each_column_and_keeps_unknown_values_last() {
    let mut ui = sample();
    assert_eq!(titles(&ui), ["Zeta", "Beta", "Alpha", "Photo Editor"]);
    for (column, descending, expected) in [
        (
            Column::Size,
            false,
            ["Beta", "Zeta", "Alpha", "Photo Editor"],
        ),
        (
            Column::Installed,
            true,
            ["Beta", "Zeta", "Alpha", "Photo Editor"],
        ),
        (
            Column::Installed,
            false,
            ["Zeta", "Beta", "Alpha", "Photo Editor"],
        ),
        (
            Column::Name,
            false,
            ["Alpha", "Beta", "Photo Editor", "Zeta"],
        ),
        (
            Column::Name,
            true,
            ["Zeta", "Photo Editor", "Beta", "Alpha"],
        ),
    ] {
        (ui.column, ui.descending) = (column, descending);
        assert_eq!(titles(&ui), expected, "{column:?} {descending}");
    }
}

#[test]
fn filters_and_search_narrow_the_list_together() {
    let mut ui = sample();
    for (filter, expected) in [
        (Filter::Desktop, vec!["Zeta", "Beta", "Alpha"]),
        (Filter::Store, vec!["Photo Editor"]),
        (Filter::Broken, vec!["Alpha"]),
    ] {
        ui.filter = filter;
        assert_eq!(titles(&ui), expected, "{filter:?}");
    }
    // Both the shown name and the package name find a Store app.
    ui.filter = Filter::All;
    for query in ["photo editor", "contoso.photo"] {
        ui.query = query.into();
        assert_eq!(titles(&ui), ["Photo Editor"], "{query}");
    }
    ui.filter = Filter::Broken;
    assert!(titles(&ui).is_empty());
}

#[test]
fn the_verdict_never_calls_a_listed_program_removed() {
    assert_eq!(verdict(Listed::Gone, Mode::Clean, 0).0, "Removed");
    for leftovers in [0, 3] {
        let (title, _, warn) = verdict(Listed::Still, Mode::Clean, leftovers);
        assert_eq!((title, warn), ("Still installed", true));
        assert!(
            !verdict(Listed::Still, Mode::Force, leftovers)
                .0
                .starts_with("Removed")
        );
        assert!(
            !verdict(Listed::Checking, Mode::Clean, leftovers)
                .0
                .starts_with("Removed")
        );
    }
}

#[test]
fn a_location_splits_into_its_name_and_folder() {
    assert_eq!(split_location(r"C:\Data\Widget"), ("Widget", r"C:\Data"));
    assert_eq!(
        split_location(r"HKCU\Run [Widget]"),
        ("Run [Widget]", "HKCU")
    );
    assert_eq!(split_location("Widget"), ("Widget", ""));
}

fn with_ui<R>(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    change: impl FnOnce(&mut UninstallUi) -> R,
) -> R {
    shell.update(cx, |shell, cx| {
        cx.notify();
        change(shell.tools.uninstall.as_mut().unwrap())
    })
}

fn opened(cx: &mut TestAppContext) -> (Entity<Shell>, AnyWindowHandle) {
    let shell = new_shell(cx);
    let window = open(cx, &shell);
    shell.update(cx, |shell, _| shell.tools.uninstall = Some(sample()));
    settle(cx, window);
    (shell, window)
}

#[gpui_kit::test]
fn the_keyboard_reaches_the_list_and_chooses_a_program(cx: &mut TestAppContext) {
    let (shell, window) = opened(cx);
    // From the search box, Tab goes over Refresh, the filters and the column titles.
    for _ in 0..12 {
        press(cx, window, "tab");
        press(cx, window, "down");
        if with_ui(cx, &shell, |ui| ui.selected.is_some()) {
            break;
        }
    }
    let chosen = |cx: &mut TestAppContext| {
        with_ui(cx, &shell, |ui| {
            ui.current.as_ref().map(|app| app.name.clone())
        })
    };
    assert_eq!(chosen(cx).as_deref(), Some("Zeta"), "the first row shown");
    press(cx, window, "down");
    assert_eq!(chosen(cx).as_deref(), Some("Beta"));
    // Enter only moves on to the panel. Nothing starts.
    press(cx, window, "enter");
    assert_eq!(with_ui(cx, &shell, |ui| ui.stage()), Stage::Ready);
    press(cx, window, "end");
    assert_eq!(
        chosen(cx).as_deref(),
        Some("Beta"),
        "the keyboard left the list"
    );
}

#[gpui_kit::test]
fn force_removal_does_not_carry_over_to_the_next_program(cx: &mut TestAppContext) {
    let (shell, _) = opened(cx);
    for (index, mode) in [(0, Mode::Force), (1, Mode::Clean)] {
        shell.update(cx, |shell, cx| shell.select_uninstall_app(index, cx));
        assert_eq!(with_ui(cx, &shell, |ui| ui.mode), mode);
    }
}

#[gpui_kit::test]
fn the_same_column_turns_the_order_around(cx: &mut TestAppContext) {
    let (shell, _) = opened(cx);
    for (column, descending) in [
        (Column::Size, false),
        (Column::Name, false),
        (Column::Name, true),
        (Column::Installed, true),
    ] {
        shell.update(cx, |shell, cx| shell.sort_uninstall(column, cx));
        assert_eq!(
            with_ui(cx, &shell, |ui| (ui.column, ui.descending)),
            (column, descending)
        );
    }
}

/// Each step draws.
#[gpui_kit::test]
fn the_panel_draws_every_step(cx: &mut TestAppContext) {
    let (shell, window) = opened(cx);
    for index in 0..4 {
        shell.update(cx, |shell, cx| shell.select_uninstall_app(index, cx));
        settle(cx, window);
        assert_eq!(with_ui(cx, &shell, |ui| ui.stage()), Stage::Ready);
    }
    with_ui(cx, &shell, |ui| {
        ui.status = Some(Arc::new(Mutex::new("Working".into())));
        assert_eq!(ui.stage(), Stage::Working);
    });
    settle(cx, window);
    with_ui(cx, &shell, |ui| {
        ui.status = None;
        ui.leftovers = Some(Arc::new(vec![leftover("data/Widget"), leftover("Widget")]));
        ui.ticked = vec![true, false];
        assert_eq!((ui.stage(), ui.listed()), (Stage::Review, Listed::Still));
    });
    settle(cx, window);
    with_ui(cx, &shell, |ui| {
        ui.selected = None;
        ui.leftovers = Some(Arc::default());
        ui.ticked.clear();
        assert_eq!((ui.stage(), ui.listed()), (Stage::Review, Listed::Gone));
    });
    settle(cx, window);
}
