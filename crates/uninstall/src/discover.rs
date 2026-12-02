//! Lists installed programs: Uninstall keys under both hives (64-bit and 32-bit views) and the
//! current user's Microsoft Store packages.

use std::collections::BTreeMap;

use crate::app::{Hive, InstalledApp, fold, from_registry_fields, from_store_json};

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
    let mut apps = registry_apps();
    apps.extend(store_apps());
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
    use super::is_kept_store_package;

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
