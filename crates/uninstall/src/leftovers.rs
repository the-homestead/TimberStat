//! Leftover model and the file-system half of the deep scan: install folders, data folders
//! under AppData / ProgramData / Program Files, Start Menu and desktop shortcuts.
//!
//! Matching is by name, and a name is only trusted when it is the program's own name. A folder
//! that matches only the publisher's name is listed as [`Confidence::Review`] and not ticked,
//! because a publisher often ships several products into one folder.

use std::fs;
use std::path::{Path, PathBuf};

use crate::app::{Hive, InstalledApp, fold};
use crate::registry;
use crate::safety::{Roots, is_protected, is_user_data, lies_within};

/// How sure the scan is that an item belongs to the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Tied to the program's own install location or uninstall entry.
    Certain,
    /// Matches the program's own name exactly.
    Likely,
    /// Matches only the publisher's name, or a shared key. Shown unticked.
    Review,
}

impl Confidence {
    /// Whether the item starts ticked in the UI.
    pub fn selected_by_default(self) -> bool {
        self != Self::Review
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeftoverKind {
    InstallFolder,
    DataFolder,
    Shortcut,
    RegistryKey,
    RegistryValue,
}

/// What a leftover points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Path(PathBuf),
    /// A registry key (`value: None`) or one value inside a key.
    Registry {
        hive: Hive,
        key: String,
        value: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leftover {
    pub kind: LeftoverKind,
    pub confidence: Confidence,
    pub target: Target,
    pub label: String,
    /// Bytes for folders and files. Zero for registry items.
    pub size_bytes: u64,
}

impl Leftover {
    /// The path or registry location as the user should read it.
    pub fn display_path(&self) -> String {
        match &self.target {
            Target::Path(path) => path.display().to_string(),
            Target::Registry { hive, key, value } => match value {
                Some(value) => format!("{}\\{key} [{value}]", hive_name(*hive)),
                None => format!("{}\\{key}", hive_name(*hive)),
            },
        }
    }
}

pub fn hive_name(hive: Hive) -> &'static str {
    match hive {
        Hive::LocalMachine => "HKLM",
        Hive::CurrentUser => "HKCU",
    }
}

/// Every leftover the scan can find for `app`, files and registry together, most certain first.
pub fn scan_leftovers(app: &InstalledApp, roots: &Roots) -> Vec<Leftover> {
    let mut out = scan_files(app, roots);
    out.extend(registry::scan_registry(app));
    out.sort_by_key(|a| (a.confidence, a.kind));
    out
}

/// File-system leftovers only.
pub fn scan_files(app: &InstalledApp, roots: &Roots) -> Vec<Leftover> {
    let mut out = Vec::new();
    let name = fold(&app.name);
    let publisher = fold(&app.publisher);
    let name_ok = name.len() >= 3;
    let publisher_ok = publisher.len() >= 3;
    let install = app.install_location.clone().filter(|path| path.is_dir());

    if let Some(dir) = &install
        && !is_user_data(dir, roots)
    {
        // Certain only when the program's own executable is inside the folder. Otherwise the
        // folder may belong to something else, so it is listed for review and not ticked.
        let own_program = app
            .icon_source
            .as_deref()
            .is_some_and(|exe| lies_within(exe, dir));
        out.push(Leftover {
            kind: LeftoverKind::InstallFolder,
            confidence: if own_program {
                Confidence::Certain
            } else {
                Confidence::Review
            },
            target: Target::Path(dir.clone()),
            label: format!("Install folder {}", dir.display()),
            size_bytes: dir_size(dir),
        });
    }

    if name_ok {
        for folder in &roots.folders {
            for child in child_dirs(folder) {
                if Some(&child) == install.as_ref() {
                    continue;
                }
                let Some(leaf) = child.file_name().map(|n| fold(&n.to_string_lossy())) else {
                    continue;
                };
                if leaf == name {
                    out.push(folder_leftover(&child, Confidence::Likely, "Data folder"));
                } else if publisher_ok && leaf == publisher {
                    out.push(folder_leftover(
                        &child,
                        Confidence::Review,
                        "Publisher folder (may hold other products)",
                    ));
                }
            }
        }

        for menu in &roots.start_menus {
            scan_menu(menu, 2, &name, &publisher, publisher_ok, &mut out);
        }
        for desktop in &roots.desktops {
            for (path, is_dir) in entries(desktop) {
                if !is_dir && is_shortcut(&path) && stem_matches(&path, &name) {
                    out.push(shortcut_leftover(&path, Confidence::Likely));
                }
            }
        }
    }

    out.retain(|leftover| match &leftover.target {
        Target::Path(path) => !is_protected(path, roots),
        Target::Registry { .. } => true,
    });
    out
}

/// Walks a Start Menu tree `levels` deep, matching entries by the program's name. A publisher
/// folder is only offered for review at the top level.
fn scan_menu(
    dir: &Path,
    levels: u32,
    name: &str,
    publisher: &str,
    publisher_ok: bool,
    out: &mut Vec<Leftover>,
) {
    for (path, is_dir) in entries(dir) {
        let leaf = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_dir {
            if fold(&leaf) == name {
                out.push(shortcut_leftover(&path, Confidence::Likely));
            } else if levels == 2 && publisher_ok && fold(&leaf) == publisher {
                out.push(shortcut_leftover(&path, Confidence::Review));
            }
            if levels > 1 {
                scan_menu(&path, levels - 1, name, publisher, publisher_ok, out);
            }
        } else if is_shortcut(&path) && stem_matches(&path, name) {
            out.push(shortcut_leftover(&path, Confidence::Likely));
        }
    }
}

fn folder_leftover(path: &Path, confidence: Confidence, what: &str) -> Leftover {
    Leftover {
        kind: LeftoverKind::DataFolder,
        confidence,
        target: Target::Path(path.to_path_buf()),
        label: format!("{what}: {}", path.display()),
        size_bytes: dir_size(path),
    }
}

fn shortcut_leftover(path: &Path, confidence: Confidence) -> Leftover {
    let size = if path.is_dir() {
        dir_size(path)
    } else {
        fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    };
    Leftover {
        kind: LeftoverKind::Shortcut,
        confidence,
        target: Target::Path(path.to_path_buf()),
        label: format!("Shortcut: {}", path.display()),
        size_bytes: size,
    }
}

fn is_shortcut(path: &Path) -> bool {
    path.extension()
        .map(|ext| {
            let ext = ext.to_string_lossy().to_ascii_lowercase();
            ext == "lnk" || ext == "url"
        })
        .unwrap_or(false)
}

fn stem_matches(path: &Path, name: &str) -> bool {
    path.file_stem()
        .map(|stem| fold(&stem.to_string_lossy()) == name)
        .unwrap_or(false)
}

/// Direct child folders, never following symlinks.
fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|(_, is_dir)| *is_dir)
        .map(|(path, _)| path)
        .collect()
}

/// Direct children as (path, is_directory). Symlinks and unreadable entries are skipped.
fn entries(dir: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    read.flatten()
        .filter_map(|entry| {
            let file_type = entry.file_type().ok()?;
            if file_type.is_symlink() {
                return None;
            }
            Some((entry.path(), file_type.is_dir()))
        })
        .collect()
}

/// Total size of a folder tree. Stops after a fixed number of entries so a huge tree cannot
/// stall the scan; the figure is then a lower bound.
pub fn dir_size(path: &Path) -> u64 {
    const MAX_ENTRIES: u32 = 200_000;
    const MAX_DEPTH: u32 = 32;
    let mut total = 0;
    let mut budget = MAX_ENTRIES;
    sum_tree(path, 0, MAX_DEPTH, &mut budget, &mut total);
    total
}

fn sum_tree(dir: &Path, depth: u32, max_depth: u32, budget: &mut u32, total: &mut u64) {
    if depth > max_depth {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            sum_tree(&entry.path(), depth + 1, max_depth, budget, total);
        } else if let Ok(meta) = entry.metadata() {
            *total += meta.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Source;

    fn app(name: &str, publisher: &str, install: Option<PathBuf>) -> InstalledApp {
        InstalledApp {
            name: name.to_string(),
            publisher: publisher.to_string(),
            version: String::new(),
            install_location: install,
            uninstall_command: Some("x.exe".to_string()),
            quiet_uninstall_command: None,
            icon_source: None,
            estimated_size_kib: None,
            install_date: None,
            store_title: None,
            source: Source::StoreApp {
                package_full_name: "x".to_string(),
            },
        }
    }

    /// Roots over a temp tree. Protected entries are left empty so the tree can live anywhere;
    /// the protection rules have their own tests in `safety`.
    fn roots_in(base: &Path) -> Roots {
        let appdata = base.join("AppData");
        let start = base.join("StartMenu");
        let desk = base.join("Desktop");
        for dir in [&appdata, &start, &desk] {
            fs::create_dir_all(dir).unwrap();
        }
        Roots {
            folders: vec![appdata],
            start_menus: vec![start],
            desktops: vec![desk],
            protected: Vec::new(),
            system_root: None,
            user_folders: Vec::new(),
        }
    }

    #[test]
    fn finds_install_data_and_shortcuts_by_name() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let install = base.path().join("Programs").join("Widget");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("widget.exe"), vec![0u8; 100]).unwrap();
        fs::create_dir_all(roots.folders[0].join("Widget")).unwrap();
        fs::write(
            roots.folders[0].join("Widget").join("settings.db"),
            vec![0u8; 50],
        )
        .unwrap();
        fs::write(roots.start_menus[0].join("Widget.lnk"), b"lnk").unwrap();
        fs::write(roots.desktops[0].join("Widget.lnk"), b"lnk").unwrap();
        fs::write(roots.desktops[0].join("Other.lnk"), b"lnk").unwrap();

        let mut program = app("Widget", "Acme", Some(install.clone()));
        program.icon_source = Some(install.join("widget.exe"));
        let found = scan_files(&program, &roots);

        let kinds: Vec<_> = found.iter().map(|l| (l.kind, l.confidence)).collect();
        assert!(kinds.contains(&(LeftoverKind::InstallFolder, Confidence::Certain)));
        assert!(kinds.contains(&(LeftoverKind::DataFolder, Confidence::Likely)));
        assert_eq!(
            kinds
                .iter()
                .filter(|(k, _)| *k == LeftoverKind::Shortcut)
                .count(),
            2,
            "Start Menu and desktop shortcut, not Other.lnk"
        );
        let install_item = found
            .iter()
            .find(|l| l.kind == LeftoverKind::InstallFolder)
            .unwrap();
        assert!(install_item.size_bytes >= 100);
    }

    #[test]
    fn publisher_folder_is_only_offered_for_review() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        fs::create_dir_all(roots.folders[0].join("Acme")).unwrap();

        let found = scan_files(&app("Widget", "Acme", None), &roots);

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].confidence, Confidence::Review);
        assert!(!found[0].confidence.selected_by_default());
    }

    #[test]
    fn short_names_do_not_match_folders() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        fs::create_dir_all(roots.folders[0].join("7z")).unwrap();

        assert!(scan_files(&app("7z", "", None), &roots).is_empty());
    }

    #[test]
    fn missing_install_folder_is_not_reported() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let gone = base.path().join("gone");
        assert!(scan_files(&app("Widget", "", Some(gone)), &roots).is_empty());
    }

    #[test]
    fn install_folder_without_the_program_file_is_review_only() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let install = base.path().join("Programs").join("Widget");
        fs::create_dir_all(&install).unwrap();

        let found = scan_files(&app("Widget", "", Some(install)), &roots);

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, LeftoverKind::InstallFolder);
        assert_eq!(found[0].confidence, Confidence::Review);
        assert!(!found[0].confidence.selected_by_default());
    }

    #[test]
    fn install_folder_with_the_program_file_is_certain() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let install = base.path().join("Programs").join("Widget");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("widget.exe"), b"exe").unwrap();
        let mut program = app("Widget", "", Some(install.clone()));
        program.icon_source = Some(install.join("widget.exe"));

        let found = scan_files(&program, &roots);

        assert_eq!(found[0].confidence, Confidence::Certain);
    }

    #[test]
    fn install_folder_inside_the_users_own_folders_is_never_offered() {
        let base = tempfile::tempdir().unwrap();
        let mut roots = roots_in(base.path());
        let documents = base.path().join("Documents");
        let install = documents.join("MyGame");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("game.exe"), b"exe").unwrap();
        fs::write(install.join("save.dat"), b"progress").unwrap();
        roots.user_folders.push(documents);
        let mut program = app("MyGame", "", Some(install.clone()));
        program.icon_source = Some(install.join("game.exe"));

        assert!(scan_files(&program, &roots).is_empty());
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join("a").join("b")).unwrap();
        fs::write(base.path().join("a").join("one.bin"), vec![0u8; 10]).unwrap();
        fs::write(
            base.path().join("a").join("b").join("two.bin"),
            vec![0u8; 32],
        )
        .unwrap();
        assert_eq!(dir_size(base.path()), 42);
    }

    #[test]
    fn display_paths_name_the_file_or_registry_location() {
        let item = |target: Target| Leftover {
            kind: LeftoverKind::DataFolder,
            confidence: Confidence::Likely,
            target,
            label: String::new(),
            size_bytes: 0,
        };
        let path = PathBuf::from("data").join("Widget");
        assert_eq!(
            item(Target::Path(path.clone())).display_path(),
            path.display().to_string()
        );
        assert_eq!(
            item(Target::Registry {
                hive: Hive::LocalMachine,
                key: r"SOFTWARE\Acme".into(),
                value: None,
            })
            .display_path(),
            r"HKLM\SOFTWARE\Acme"
        );
        assert_eq!(
            item(Target::Registry {
                hive: Hive::CurrentUser,
                key: r"SOFTWARE\Run".into(),
                value: Some("Widget".into()),
            })
            .display_path(),
            r"HKCU\SOFTWARE\Run [Widget]"
        );
    }

    #[test]
    fn start_menu_folders_match_by_name_and_publisher_two_levels_deep() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let menu = &roots.start_menus[0];
        fs::create_dir_all(menu.join("Widget")).unwrap();
        fs::write(menu.join("Widget").join("Help.lnk"), b"lnk").unwrap();
        fs::create_dir_all(menu.join("Acme").join("Tools")).unwrap();
        fs::write(menu.join("Acme").join("Widget.url"), b"url").unwrap();
        // Deeper than two levels is not searched.
        fs::create_dir_all(menu.join("Acme").join("Tools").join("Widget")).unwrap();
        fs::write(menu.join("readme.txt"), b"x").unwrap();

        let found = scan_files(&app("Widget", "Acme", None), &roots);
        let mut paths: Vec<(PathBuf, Confidence)> = found
            .iter()
            .filter_map(|item| match &item.target {
                Target::Path(path) => Some((path.clone(), item.confidence)),
                Target::Registry { .. } => None,
            })
            .collect();
        paths.sort();
        let mut expected = vec![
            (menu.join("Acme"), Confidence::Review),
            (menu.join("Acme").join("Widget.url"), Confidence::Likely),
            (menu.join("Widget"), Confidence::Likely),
        ];
        expected.sort();
        assert_eq!(paths, expected);
        let folder = found
            .iter()
            .find(|item| item.target == Target::Path(menu.join("Widget")))
            .unwrap();
        assert_eq!(
            folder.size_bytes, 3,
            "a folder shortcut counts its contents"
        );
    }

    #[test]
    fn the_install_folder_is_not_listed_twice_when_it_sits_in_a_data_root() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let install = roots.folders[0].join("Widget");
        fs::create_dir_all(&install).unwrap();
        let found = scan_files(&app("Widget", "", Some(install.clone())), &roots);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, LeftoverKind::InstallFolder);
    }

    #[test]
    fn protected_matches_are_dropped() {
        let base = tempfile::tempdir().unwrap();
        let mut roots = roots_in(base.path());
        let data = roots.folders[0].join("Widget");
        fs::create_dir_all(&data).unwrap();
        roots.protected.push(data);
        assert!(scan_files(&app("Widget", "", None), &roots).is_empty());
    }

    #[test]
    fn full_scan_sorts_by_confidence_then_kind() {
        let base = tempfile::tempdir().unwrap();
        let roots = roots_in(base.path());
        let install = base.path().join("Programs").join("Widget");
        fs::create_dir_all(&install).unwrap();
        fs::create_dir_all(roots.folders[0].join("Acme")).unwrap();
        fs::create_dir_all(roots.folders[0].join("Widget")).unwrap();
        fs::write(install.join("widget.exe"), b"exe").unwrap();
        let mut program = app("Widget", "Acme", Some(install.clone()));
        program.icon_source = Some(install.join("widget.exe"));
        let found = scan_leftovers(&program, &roots);
        let order: Vec<(Confidence, LeftoverKind)> = found
            .iter()
            .map(|item| (item.confidence, item.kind))
            .collect();
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(order, sorted);
        assert_eq!(
            order.first(),
            Some(&(Confidence::Certain, LeftoverKind::InstallFolder))
        );
    }

    #[test]
    fn unreadable_or_missing_folders_contribute_nothing() {
        let missing = std::env::temp_dir().join("timberstat-test-never-created-dir");
        assert_eq!(dir_size(&missing), 0);
        assert!(entries(&missing).is_empty());
        assert!(child_dirs(&missing).is_empty());
    }

    #[test]
    fn very_deep_trees_stop_at_the_depth_limit() {
        let base = tempfile::tempdir().unwrap();
        let mut deep = base.path().to_path_buf();
        for _ in 0..34 {
            deep.push("d");
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("hidden.bin"), vec![0u8; 9]).unwrap();
        fs::write(base.path().join("top.bin"), vec![0u8; 4]).unwrap();
        assert_eq!(
            dir_size(base.path()),
            4,
            "files below the depth limit are not counted"
        );
    }

    #[test]
    fn hive_names_are_the_short_forms() {
        assert_eq!(hive_name(Hive::LocalMachine), "HKLM");
        assert_eq!(hive_name(Hive::CurrentUser), "HKCU");
    }
}
