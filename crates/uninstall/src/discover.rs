//! Lists installed programs: Uninstall keys under both hives (64-bit and 32-bit views) and the
//! current user's Microsoft Store packages.

use std::collections::BTreeMap;

use crate::app::{Hive, InstalledApp, Source, fold, from_registry_fields, from_store_json};

/// Registry values read from each Uninstall key. Anything else is ignored.
const FIELDS: &[&str] = &[
    "DisplayName",
    "Publisher",
    "DisplayVersion",
    "DisplayIcon",
    "InstallLocation",
    "UninstallString",
    "QuietUninstallString",
    "EstimatedSize",
    "InstallDate",
    "SystemComponent",
    "ReleaseType",
    "ParentKeyName",
];

/// Every program the current user can see, sorted by name. Entries that appear under more than
/// one key (a per-user and a per-machine install of the same version) are listed once.
pub fn installed_apps() -> Vec<InstalledApp> {
    // Each PowerShell call takes a second or two, so they run side by side.
    let mut apps = std::thread::scope(|scope| {
        let store = scope.spawn(store_apps);
        let titles = scope.spawn(start_menu_titles);
        let mut apps = registry_apps();
        let titles = titles.join().unwrap_or_default();
        apps.extend(store.join().unwrap_or_default().into_iter().map(|mut app| {
            app.store_title = package_family(&app).and_then(|family| titles.get(&family).cloned());
            app
        }));
        apps
    });
    apps.sort_by_key(|app| fold(&app.name));
    let mut seen = std::collections::HashSet::new();
    apps.retain(|app| seen.insert((fold(&app.name), fold(&app.version))));
    apps
}

#[cfg(windows)]
fn registry_apps() -> Vec<InstalledApp> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

    let mut apps = Vec::new();
    let roots = [
        (Hive::LocalMachine, HKEY_LOCAL_MACHINE, UNINSTALL, KEY_READ),
        (
            Hive::LocalMachine,
            HKEY_LOCAL_MACHINE,
            UNINSTALL_32,
            KEY_READ,
        ),
        (Hive::CurrentUser, HKEY_CURRENT_USER, UNINSTALL, KEY_READ),
    ];
    for (hive, predef, path, flags) in roots {
        let Ok(uninstall) = RegKey::predef(predef).open_subkey_with_flags(path, flags) else {
            continue;
        };
        for sub in uninstall.enum_keys().flatten() {
            let Ok(entry) = uninstall.open_subkey_with_flags(&sub, KEY_READ) else {
                continue;
            };
            let mut fields = BTreeMap::new();
            for field in FIELDS {
                if let Ok(text) = entry.get_value::<String, _>(field) {
                    fields.insert(field.to_string(), text);
                } else if let Ok(number) = entry.get_value::<u32, _>(field) {
                    fields.insert(field.to_string(), number.to_string());
                }
            }
            let key = format!(r"{path}\{sub}");
            if let Some(app) = from_registry_fields(hive, &key, &fields) {
                apps.push(app);
            }
        }
    }
    apps
}

#[cfg(not(windows))]
fn registry_apps() -> Vec<InstalledApp> {
    Vec::new()
}

/// Current user's Store packages, minus frameworks and packages Windows will not let go.
fn store_apps() -> Vec<InstalledApp> {
    const SCRIPT: &str = "Get-AppxPackage | Where-Object { -not $_.NonRemovable -and -not $_.IsFramework } \
         | Select-Object Name,Publisher,Version,PackageFullName | ConvertTo-Json -Compress";
    let Ok(text) = crate::remove::powershell(SCRIPT) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim()) else {
        return Vec::new();
    };
    let records = match value {
        serde_json::Value::Array(items) => items,
        single => vec![single],
    };
    records
        .iter()
        .filter_map(from_store_json)
        .filter(|app| !is_kept_store_package(&app.name))
        .collect()
}

/// Start menu names by package family, for families with exactly one entry there. With several,
/// none of them names the package as a whole.
fn start_menu_titles() -> BTreeMap<String, String> {
    const SCRIPT: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
         Get-StartApps | Where-Object { $_.AppID -like '*!*' } \
         | Select-Object Name,AppID | ConvertTo-Json -Compress";
    crate::remove::powershell(SCRIPT)
        .ok()
        .and_then(|text| serde_json::from_str(text.trim().trim_start_matches('\u{feff}')).ok())
        .map(|value| titles_by_family(&value))
        .unwrap_or_default()
}

fn titles_by_family(value: &serde_json::Value) -> BTreeMap<String, String> {
    let records = match value {
        serde_json::Value::Array(items) => items.as_slice(),
        single => std::slice::from_ref(single),
    };
    let mut found: BTreeMap<String, Option<String>> = BTreeMap::new();
    for record in records {
        let text = |field: &str| record.get(field).and_then(|value| value.as_str());
        let (Some(name), Some((family, _))) = (
            text("Name").map(str::trim).filter(|name| !name.is_empty()),
            text("AppID").and_then(|id| id.split_once('!')),
        ) else {
            continue;
        };
        found
            .entry(family.to_ascii_lowercase())
            .and_modify(|title| *title = None)
            .or_insert_with(|| Some(name.to_string()));
    }
    found
        .into_iter()
        .filter_map(|(family, title)| Some((family, title?)))
        .collect()
}

/// `Name_1.0.0.0_x64__publisher` belongs to the family `name_publisher`.
fn package_family(app: &InstalledApp) -> Option<String> {
    let Source::StoreApp { package_full_name } = &app.source else {
        return None;
    };
    let name = package_full_name.split('_').next()?;
    let publisher = package_full_name.rsplit('_').next()?;
    Some(format!("{name}_{publisher}").to_ascii_lowercase())
}

/// Store packages that Windows or other installed software depends on, or that people almost
/// never want removed. Hidden from the list. Compared case-insensitively, by full package name.
const KEPT_STORE_PACKAGES: &[&str] = &[
    // Start menu, Store and shell pieces
    "Microsoft.StartExperiencesApp",
    "Microsoft.StorePurchaseApp",
    "Microsoft.WindowsStore",
    "Microsoft.WidgetsPlatformRuntime",
    "MicrosoftWindows.Client.WebExperience",
    "MicrosoftWindows.CrossDevice",
    "Microsoft.ApplicationCompatibilityEnhancements",
    "Microsoft.Ink.Handwriting.Main.en-US.1.0.1",
    // Package managers
    "Microsoft.Winget.Source",
    "Microsoft.Winget.Fonts.Source",
    // Runtimes and shared services used by other programs
    "MicrosoftCorporationII.WinAppRuntime.Singleton",
    "MicrosoftCorporationII.WinAppRuntime.Main.1.8",
    "Microsoft.Office.ActionsServer",
    "Microsoft.OfficePushNotificationUtility",
    "AdobeNotificationClient",
    "aimgr",
    // Xbox sign-in and overlay services
    "Microsoft.XboxIdentityProvider",
    "Microsoft.Xbox.TCUI",
    "Microsoft.XboxSpeechToTextOverlay",
    // PowerToys shell integration and sparse packages
    "Microsoft.PowerToys.SparseApp",
    "Microsoft.PowerToys.FileLocksmithContextMenu",
    "Microsoft.PowerToys.ImageResizerContextMenu",
    "Microsoft.PowerToys.PowerRenameContextMenu",
    // Media codecs and audio decoders shared by other programs
    "Microsoft.AV1VideoExtension",
    "Microsoft.AVCEncoderVideoExtension",
    "Microsoft.HEIFImageExtension",
    "Microsoft.HEVCVideoExtension",
    "Microsoft.MPEG2VideoExtension",
    "Microsoft.RawImageExtension",
    "Microsoft.VP9VideoExtensions",
    "Microsoft.WebMediaExtensions",
    "Microsoft.WebpImageExtension",
    "DolbyLaboratories.DolbyAC4DecoderOEM",
    "DolbyLaboratories.DolbyDigitalPlusDecoderOEM",
    "DTSInc.DTSCustomforAsus",
];

/// True for packages in [`KEPT_STORE_PACKAGES`], and for the `Windows.*` shell components
/// (`Windows.CBSPreview`, `Windows.PrintDialog`, …), which are not user programs.
fn is_kept_store_package(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.starts_with("windows.") {
        return true;
    }
    KEPT_STORE_PACKAGES
        .iter()
        .any(|kept| kept.to_ascii_lowercase() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_takes_its_start_menu_name_only_when_there_is_one() {
        let titles = titles_by_family(&serde_json::json!([
            { "Name": "Media Player", "AppID": "Contoso.Zune_abc!App" },
            { "Name": "Word", "AppID": "Contoso.Office_abc!Word" },
            { "Name": "Excel", "AppID": "Contoso.Office_abc!Excel" },
            { "Name": "Notepad", "AppID": "C:\\notepad.exe" },
        ]));
        assert_eq!(titles.len(), 1);
        let app = from_store_json(&serde_json::json!({
            "Name": "Contoso.Zune",
            "PackageFullName": "Contoso.Zune_1.2.0.0_x64__abc",
        }))
        .unwrap();
        assert_eq!(titles[&package_family(&app).unwrap()], "Media Player");
    }

    #[test]
    fn the_list_is_sorted_by_name_and_has_no_repeats() {
        let apps = installed_apps();
        let keys: Vec<(String, String)> = apps
            .iter()
            .map(|app| (fold(&app.name), fold(&app.version)))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            keys.iter().map(|k| &k.0).collect::<Vec<_>>(),
            sorted.iter().map(|k| &k.0).collect::<Vec<_>>()
        );
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
        assert!(
            apps.iter()
                .all(|app| !app.is_store_app() || !is_kept_store_package(&app.name)),
            "kept Store packages are hidden"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_registered_program_is_listed_with_its_values() {
        use crate::app::Source;
        use crate::test_registry::{KeyGuard, unique};

        let name = unique("Listed");
        let entry = KeyGuard::create(&format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{name}"
        ));
        entry
            .set("DisplayName", &name)
            .set("Publisher", "Acme")
            .set("DisplayVersion", "1.2")
            .set("UninstallString", r#""C:\Acme\uninstall.exe" /S"#)
            .set_dword("EstimatedSize", 42);
        // A second key for the same program and version is listed once.
        let twin = KeyGuard::create(&format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{name}-twin"
        ));
        twin.set("DisplayName", &name)
            .set("DisplayVersion", "1.2")
            .set("UninstallString", r#""C:\Acme\uninstall.exe" /S"#);
        // Not a program: a system component.
        let hidden = KeyGuard::create(&format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{}",
            unique("Component")
        ));
        hidden
            .set("DisplayName", "Hidden component")
            .set("UninstallString", "x.exe")
            .set_dword("SystemComponent", 1);

        let apps = installed_apps();
        let listed: Vec<&InstalledApp> = apps.iter().filter(|app| app.name == name).collect();
        assert_eq!(listed.len(), 1, "listed once");
        let app = listed[0];
        assert_eq!(app.publisher, "Acme");
        assert_eq!(app.version, "1.2");
        assert_eq!(app.estimated_size_kib, Some(42));
        assert!(matches!(
            &app.source,
            Source::Registry {
                hive: Hive::CurrentUser,
                ..
            }
        ));
        assert!(apps.iter().all(|app| app.name != "Hidden component"));
    }

    #[test]
    fn kept_packages_are_hidden_and_ordinary_ones_are_not() {
        assert!(is_kept_store_package("Microsoft.StartExperiencesApp"));
        assert!(is_kept_store_package("microsoft.storepurchaseapp"));
        assert!(is_kept_store_package("Windows.CBSPreview"));
        assert!(!is_kept_store_package("Microsoft.Windows.Photos"));
        assert!(!is_kept_store_package("Microsoft.WindowsCalculator"));
        assert!(!is_kept_store_package("Microsoft.Paint"));
        assert!(!is_kept_store_package("Canva.Affinity"));
    }
}
