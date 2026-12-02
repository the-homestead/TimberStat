//! Registry half of the deep scan. Finds the program's Uninstall entry (if it survived the
//! vendor's uninstaller), its vendor keys under `Software`, App Paths entries and Run values
//! that point into its install folder.
//!
//! Only Windows has a registry. Elsewhere the scan finds nothing.

use std::path::Path;

#[cfg(windows)]
use crate::app::Source;
#[cfg(any(windows, test))]
use crate::app::fold;
use crate::app::{Hive, InstalledApp};
use crate::leftovers::Leftover;

/// True when registry or shortcut text names a location inside `folder`. Comparison ignores
/// case, quotes and the slash direction, so `"C:/Tools/x.exe"` is inside `C:\Tools`.
#[cfg(any(windows, test))]
pub(crate) fn points_into(text: &str, folder: &Path) -> bool {
    let normal = |s: &str| {
        s.trim()
            .trim_matches('"')
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    let text = normal(text);
    let folder = normal(&folder.to_string_lossy());
    if folder.is_empty() {
        return false;
    }
    text == folder || text.starts_with(&format!("{folder}\\"))
}

/// Registry leftovers for `app`. Empty on platforms without a registry.
#[cfg(windows)]
pub fn scan_registry(app: &InstalledApp) -> Vec<Leftover> {
    use crate::leftovers::{Confidence, LeftoverKind, Target};
    use winreg::enums::KEY_READ;

    const SOFTWARE: &str = "SOFTWARE";
    const SOFTWARE_32: &str = r"SOFTWARE\WOW6432Node";
    const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
    const RUN_ONCE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce";
    const HIVES: [Hive; 2] = [Hive::LocalMachine, Hive::CurrentUser];

    let key_item = |hive: Hive, key: String, confidence: Confidence, label: &str| Leftover {
        kind: LeftoverKind::RegistryKey,
        confidence,
        target: Target::Registry {
            hive,
            key: key.clone(),
            value: None,
        },
        label: format!("{label}: {}\\{key}", crate::leftovers::hive_name(hive)),
        size_bytes: 0,
    };
    let value_item = |hive: Hive, key: &str, value: String, confidence: Confidence| Leftover {
        kind: LeftoverKind::RegistryValue,
        confidence,
        target: Target::Registry {
            hive,
            key: key.to_string(),
            value: Some(value.clone()),
        },
        label: format!(
            "Startup value: {}\\{key} [{value}]",
            crate::leftovers::hive_name(hive)
        ),
        size_bytes: 0,
    };
    let open = |hive: Hive, path: &str| -> Option<winreg::RegKey> {
        crate::remove::predef(hive)
            .open_subkey_with_flags(path, KEY_READ)
            .ok()
    };

    let name = fold(&app.name);
    let publisher = fold(&app.publisher);
    let name_ok = name.len() >= 3;
    let publisher_ok = publisher.len() >= 3;
    let mut out = Vec::new();

    // The program's own Uninstall entry, when the vendor's uninstaller left it behind.
    if let Source::Registry { hive, key } = &app.source
        && open(*hive, key).is_some()
    {
        out.push(key_item(
            *hive,
            key.clone(),
            Confidence::Certain,
            "Uninstall entry",
        ));
    }

    // Vendor keys: `Software\<Name>`, or `Software\<Vendor>\<Name>`.
    if name_ok {
        for hive in HIVES {
            for software in [SOFTWARE, SOFTWARE_32] {
                let Some(root) = open(hive, software) else {
                    continue;
                };
                for vendor in root.enum_keys().flatten() {
                    let vendor_path = format!(r"{software}\{vendor}");
                    if fold(&vendor) == name {
                        out.push(key_item(
                            hive,
                            vendor_path,
                            Confidence::Likely,
                            "Registry key",
                        ));
                        continue;
                    }
                    let Ok(vendor_key) = root.open_subkey_with_flags(&vendor, KEY_READ) else {
                        continue;
                    };
                    for product in vendor_key.enum_keys().flatten() {
                        if fold(&product) != name {
                            continue;
                        }
                        // A vendor key shared by several products (Microsoft, for one) is only
                        // offered for review. Its own vendor name makes the match likely.
                        let confidence = if publisher_ok && fold(&vendor) == publisher {
                            Confidence::Likely
                        } else {
                            Confidence::Review
                        };
                        out.push(key_item(
                            hive,
                            format!(r"{vendor_path}\{product}"),
                            confidence,
                            "Registry key",
                        ));
                    }
                }
            }
        }
    }

    if let Some(dir) = app.install_location.as_deref() {
        for hive in HIVES {
            // App Paths: `<exe>` whose default value or `Path` lies in the install folder.
            if let Some(app_paths) = open(hive, APP_PATHS) {
                for exe in app_paths.enum_keys().flatten() {
                    let Ok(sub) = app_paths.open_subkey_with_flags(&exe, KEY_READ) else {
                        continue;
                    };
                    let default: String = sub.get_value("").unwrap_or_default();
                    let path: String = sub.get_value("Path").unwrap_or_default();
                    if points_into(&default, dir) || points_into(&path, dir) {
                        out.push(key_item(
                            hive,
                            format!(r"{APP_PATHS}\{exe}"),
                            Confidence::Certain,
                            "App Paths entry",
                        ));
                    }
                }
            }
            // Startup: values that launch something from the install folder.
            for run in [RUN, RUN_ONCE] {
                let Some(key) = open(hive, run) else {
                    continue;
                };
                for value in key.enum_values().flatten().map(|(n, _)| n) {
                    let data: String = key.get_value(&value).unwrap_or_default();
                    if points_into(&data, dir) {
                        out.push(value_item(hive, run, value, Confidence::Certain));
                    } else if name_ok && fold(&value) == name {
                        out.push(value_item(hive, run, value, Confidence::Likely));
                    }
                }
            }
        }
    }

    out
}

/// Registry leftovers for `app`. Empty on platforms without a registry.
#[cfg(not(windows))]
pub fn scan_registry(_app: &InstalledApp) -> Vec<Leftover> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_into_matches_the_folder_and_its_children_only() {
        let folder = Path::new(r"C:\Tools\Widget");
        assert!(points_into(r#""C:\Tools\Widget\widget.exe" --run"#, folder));
        assert!(points_into(r"c:/tools/widget/widget.exe", folder));
        assert!(points_into(r"C:\Tools\Widget", folder));
        assert!(!points_into(r"C:\Tools\Widget2\x.exe", folder));
        assert!(!points_into(r"C:\Tools\Other\x.exe", folder));
        assert!(!points_into("", folder));
    }
}
