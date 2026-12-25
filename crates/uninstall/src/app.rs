//! The installed-program model, and the parsers that turn registry values or Store package
//! records into it. Parsing is pure so it can be tested without a registry.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Which registry hive an entry came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

/// Where an installed program is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// An Uninstall key. `key` is the path under the hive, for example
    /// `SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{GUID}`.
    Registry { hive: Hive, key: String },
    /// A Microsoft Store (AppX) package for the current user.
    StoreApp { package_full_name: String },
}

/// One program the user can remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// Where the program was installed, from `InstallLocation` or the uninstaller's folder.
    pub install_location: Option<PathBuf>,
    /// The vendor's own uninstall command (`UninstallString`).
    pub uninstall_command: Option<String>,
    /// The silent uninstall command (`QuietUninstallString`), when the vendor provides one.
    pub quiet_uninstall_command: Option<String>,
    /// The executable whose shell icon represents the program (`DisplayIcon`, else the uninstaller).
    pub icon_source: Option<PathBuf>,
    pub estimated_size_kib: Option<u64>,
    /// As the registry holds it, usually `20260131`. See [`InstalledApp::installed_on`].
    pub install_date: Option<String>,
    /// The Start menu name of a Store app. `name` keeps the package name, which removal and
    /// the hidden-package list go by.
    pub store_title: Option<String>,
    pub source: Source,
}

impl InstalledApp {
    pub fn is_store_app(&self) -> bool {
        matches!(self.source, Source::StoreApp { .. })
    }

    /// The name to show. A Store app's own name is a package name, so its Start menu name is
    /// used, or failing that the readable part of the package name.
    pub fn title(&self) -> String {
        if !self.is_store_app() {
            return self.name.clone();
        }
        self.store_title
            .clone()
            .unwrap_or_else(|| readable_package_name(&self.name))
    }

    /// The install date as `2026-01-31`. `None` when it is absent or not year first: in a date
    /// like `3/4/2026` the day and the month cannot be told apart.
    pub fn installed_on(&self) -> Option<String> {
        let text = self.install_date.as_deref()?.trim();
        let digits: String = match text.len() {
            8 => text.to_string(),
            10 if text.split('-').map(str::len).eq([4, 2, 2]) => text.replace('-', ""),
            _ => return None,
        };
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let (year, month, day) = (&digits[..4], &digits[4..6], &digits[6..]);
        let within = |text: &str, low: u32, high: u32| {
            text.parse::<u32>()
                .is_ok_and(|number| (low..=high).contains(&number))
        };
        (within(year, 1980, 9999) && within(month, 1, 12) && within(day, 1, 31))
            .then(|| format!("{year}-{month}-{day}"))
    }

    /// Why the vendor's uninstaller cannot run: the drive it was installed on is not connected,
    /// or its file was deleted. `None` when the file is present, or when the command does not name
    /// a file that can be checked (MSI and other installer front-ends).
    pub fn missing_uninstaller(&self) -> Option<String> {
        let command = self
            .uninstall_command
            .as_deref()
            .or(self.quiet_uninstall_command.as_deref())?;
        missing_reason(&exe_of_command(command)?)
    }
}

/// `Contoso.PhotoEditor` becomes `Photo Editor`: the part after the publisher, split into words.
/// A name whose last part says too little (`tool.cli`) is kept whole.
fn readable_package_name(name: &str) -> String {
    let part = name.rsplit('.').next().unwrap_or(name);
    if part.chars().filter(|c| c.is_alphabetic()).count() < 4 {
        return name.to_string();
    }
    let chars: Vec<char> = part.chars().collect();
    let mut out = String::new();
    for (at, &ch) in chars.iter().enumerate() {
        if at > 0 && ch.is_uppercase() {
            let after_lower = chars[at - 1].is_lowercase();
            let ends_capitals = chars[at - 1].is_uppercase()
                && chars.get(at + 1).is_some_and(|next| next.is_lowercase());
            if after_lower || ends_capitals {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    out
}

/// `None` when `path` exists; otherwise a sentence saying whether its drive or the file is gone.
fn missing_reason(path: &std::path::Path) -> Option<String> {
    if path.exists() {
        return None;
    }
    let drive = path.components().next().and_then(|part| match part {
        std::path::Component::Prefix(prefix) => {
            Some(prefix.as_os_str().to_string_lossy().into_owned())
        }
        _ => None,
    });
    match drive {
        Some(drive) if !PathBuf::from(format!("{drive}\\")).exists() => Some(format!(
            "Drive {drive} is not connected, so its uninstaller cannot run."
        )),
        _ => Some(format!("The uninstaller is missing: {}", path.display())),
    }
}

/// Lowercase, trimmed, internal whitespace collapsed. Names are compared in this form.
pub fn fold(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Release types that mark a patch rather than a program.
const PATCH_RELEASE_TYPES: &[&str] = &[
    "update",
    "hotfix",
    "security update",
    "service pack",
    "update rollup",
];

/// Builds a program from one Uninstall key's values. Returns `None` for entries that are not
/// separate programs: system components, patches, child entries, nameless entries, and entries
/// with no uninstall command (nothing could be run for them).
pub fn from_registry_fields(
    hive: Hive,
    key: &str,
    fields: &BTreeMap<String, String>,
) -> Option<InstalledApp> {
    let get = |name: &str| {
        fields
            .get(name)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    };
    if get("SystemComponent") == Some("1") || get("ParentKeyName").is_some() {
        return None;
    }
    let release = get("ReleaseType").map(fold).unwrap_or_default();
    if PATCH_RELEASE_TYPES.contains(&release.as_str()) {
        return None;
    }
    let name = get("DisplayName")?.to_string();
    let uninstall_command = get("UninstallString").map(str::to_string);
    let quiet_uninstall_command = get("QuietUninstallString").map(str::to_string);
    if uninstall_command.is_none() && quiet_uninstall_command.is_none() {
        return None;
    }
    let install_location = get("InstallLocation")
        .map(|path| PathBuf::from(path.trim_matches('"')))
        .or_else(|| uninstall_command.as_deref().and_then(folder_of_command));
    let icon_source = get("DisplayIcon")
        .map(|icon| PathBuf::from(strip_icon_index(icon)))
        .filter(|path| path.is_absolute())
        .or_else(|| {
            uninstall_command
                .as_deref()
                .or(quiet_uninstall_command.as_deref())
                .and_then(exe_of_command)
        });
    Some(InstalledApp {
        name,
        publisher: get("Publisher").unwrap_or_default().to_string(),
        version: get("DisplayVersion").unwrap_or_default().to_string(),
        install_location,
        uninstall_command,
        quiet_uninstall_command,
        icon_source,
        estimated_size_kib: get("EstimatedSize").and_then(|value| value.parse().ok()),
        install_date: get("InstallDate").map(str::to_string),
        store_title: None,
        source: Source::Registry {
            hive,
            key: key.to_string(),
        },
    })
}

/// Drops the icon index the registry appends after a comma: `app.exe,0` becomes `app.exe`.
fn strip_icon_index(icon: &str) -> &str {
    // The index follows the closing quote (`"C:\x.exe",0`), so it goes before the quotes do.
    let trimmed = icon.trim();
    let path = match trimmed.rfind(',') {
        Some(comma) if trimmed[comma + 1..].trim().parse::<i64>().is_ok() => &trimmed[..comma],
        _ => trimmed,
    };
    path.trim().trim_matches('"').trim()
}

/// The program an uninstall command runs: its first `.exe`, when that is an absolute path.
/// Installer front-ends (`msiexec`, `cmd`, `rundll32`) do not count.
pub(crate) fn exe_of_command(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    let program = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let end = lower.find(".exe")? + 4;
        &trimmed[..end]
    };
    let path = PathBuf::from(program);
    let file = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if matches!(file.as_str(), "msiexec.exe" | "cmd.exe" | "rundll32.exe") {
        return None;
    }
    if !path.is_absolute() {
        return None;
    }
    Some(path)
}

/// The folder that holds the uninstaller program, when the command names one.
fn folder_of_command(command: &str) -> Option<PathBuf> {
    exe_of_command(command)?.parent().map(PathBuf::from)
}

/// Builds a program from one record of `Get-AppxPackage | ConvertTo-Json`. Store packages have
/// no install folder or vendor command here; they are removed by package full name.
pub fn from_store_json(value: &serde_json::Value) -> Option<InstalledApp> {
    let text = |field: &str| {
        value
            .get(field)
            .and_then(|found| found.as_str())
            .map(str::trim)
            .filter(|found| !found.is_empty())
    };
    let name = text("Name")?.to_string();
    let package_full_name = text("PackageFullName")?.to_string();
    Some(InstalledApp {
        name,
        publisher: text("Publisher").unwrap_or_default().to_string(),
        version: text("Version").unwrap_or_default().to_string(),
        install_location: None,
        uninstall_command: None,
        quiet_uninstall_command: None,
        icon_source: None,
        estimated_size_kib: None,
        install_date: None,
        store_title: None,
        source: Source::StoreApp { package_full_name },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn key() -> &'static str {
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{ABC}"
    }

    fn store(name: &str) -> InstalledApp {
        let record = serde_json::json!({ "Name": name, "PackageFullName": format!("{name}_1") });
        from_store_json(&record).unwrap()
    }

    #[test]
    fn a_store_app_shows_its_start_menu_name_or_a_readable_package_name() {
        for (package, title) in [
            ("Contoso.RealtekAudioControl", "Realtek Audio Control"),
            ("NVIDIACorp.NVIDIAControlPanel", "NVIDIA Control Panel"),
            ("Contoso.Windows.DevHome", "Dev Home"),
            ("Claude", "Claude"),
            ("tool.cli", "tool.cli"),
            ("Contoso.Runtime.1.8", "Contoso.Runtime.1.8"),
        ] {
            assert_eq!(store(package).title(), title);
        }
        let mut app = store("Contoso.ZuneMusic");
        app.store_title = Some("Media Player".into());
        assert_eq!(app.title(), "Media Player");
        assert_eq!(
            app.name, "Contoso.ZuneMusic",
            "removal goes by the package name"
        );
    }

    #[test]
    fn install_dates_are_read_only_when_the_order_is_certain() {
        let on = |date: &str| {
            let mut app = store("Widget");
            app.install_date = Some(date.into());
            app.installed_on()
        };
        assert_eq!(on("20260131").as_deref(), Some("2026-01-31"));
        assert_eq!(on("2026-01-31").as_deref(), Some("2026-01-31"));
        for unclear in ["3/4/2026", "20261301", "1767225600", "", "2026年1月"] {
            assert_eq!(on(unclear), None, "{unclear}");
        }
    }

    #[test]
    fn builds_program_from_uninstall_values() {
        let app = from_registry_fields(
            Hive::LocalMachine,
            key(),
            &fields(&[
                ("DisplayName", "  Widget   Pro "),
                ("Publisher", "Acme"),
                ("DisplayVersion", "2.1"),
                ("InstallLocation", r"C:\Program Files\Widget"),
                ("UninstallString", r#""C:\Program Files\Widget\unins.exe""#),
                ("EstimatedSize", "2048"),
            ]),
        )
        .expect("a program");
        assert_eq!(app.name, "Widget   Pro");
        assert_eq!(app.publisher, "Acme");
        assert_eq!(app.estimated_size_kib, Some(2048));
        assert_eq!(
            app.install_location,
            Some(PathBuf::from(r"C:\Program Files\Widget"))
        );
        assert!(!app.is_store_app());
    }

    #[test]
    fn skips_system_components_patches_and_children() {
        for extra in [
            ("SystemComponent", "1"),
            ("ReleaseType", "Hotfix"),
            ("ParentKeyName", "{PARENT}"),
        ] {
            let got = from_registry_fields(
                Hive::CurrentUser,
                key(),
                &fields(&[
                    ("DisplayName", "X App"),
                    ("UninstallString", r"C:\x\u.exe"),
                    extra,
                ]),
            );
            assert!(got.is_none(), "{extra:?} should be skipped");
        }
    }

    #[test]
    fn skips_entries_without_name_or_command() {
        assert!(
            from_registry_fields(
                Hive::CurrentUser,
                key(),
                &fields(&[("UninstallString", r"C:\x\u.exe")])
            )
            .is_none()
        );
        assert!(
            from_registry_fields(Hive::CurrentUser, key(), &fields(&[("DisplayName", "Y")]))
                .is_none()
        );
    }

    #[cfg(windows)]
    #[test]
    fn install_folder_comes_from_uninstaller_unless_it_is_an_installer_front_end() {
        let app = from_registry_fields(
            Hive::LocalMachine,
            key(),
            &fields(&[
                ("DisplayName", "Tool"),
                ("UninstallString", r"C:\Tools\Tool\unins000.exe /SILENT"),
            ]),
        )
        .unwrap();
        assert_eq!(app.install_location, Some(PathBuf::from(r"C:\Tools\Tool")));

        let msi = from_registry_fields(
            Hive::LocalMachine,
            key(),
            &fields(&[
                ("DisplayName", "Tool"),
                ("UninstallString", "MsiExec.exe /X{ABC}"),
            ]),
        )
        .unwrap();
        assert_eq!(msi.install_location, None);
    }

    #[test]
    fn store_record_parses_by_full_name() {
        let value = serde_json::json!({
            "Name": "Microsoft.ZuneMusic",
            "Publisher": "CN=Microsoft",
            "Version": "11.2.0.0",
            "PackageFullName": "Microsoft.ZuneMusic_11.2.0.0_x64__8wekyb3d8bbwe"
        });
        let app = from_store_json(&value).expect("a store app");
        assert!(app.is_store_app());
        assert_eq!(app.name, "Microsoft.ZuneMusic");
        assert!(from_store_json(&serde_json::json!({"Name": "x"})).is_none());
    }

    #[test]
    fn missing_uninstaller_is_reported_and_present_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let present = dir.path().join("unins000.exe");
        std::fs::write(&present, b"").unwrap();
        let mut app = from_store_json(&serde_json::json!({
            "Name": "x", "PackageFullName": "x_1"
        }))
        .unwrap();
        app.uninstall_command = Some(format!("\"{}\" /S", present.display()));
        assert_eq!(app.missing_uninstaller(), None);

        app.uninstall_command = Some(format!("\"{}\" /S", dir.path().join("gone.exe").display()));
        let reason = app.missing_uninstaller().expect("reported");
        assert!(reason.contains("gone.exe"), "{reason}");

        // MSI commands name no file to check.
        app.uninstall_command = Some("MsiExec.exe /X{ABC}".to_string());
        assert_eq!(app.missing_uninstaller(), None);
    }

    #[test]
    fn fold_ignores_case_and_spacing() {
        assert_eq!(fold("  Google   Chrome "), "google chrome");
    }

    #[test]
    fn icon_index_after_a_comma_is_dropped() {
        assert_eq!(strip_icon_index(r"C:\App\app.exe,0"), r"C:\App\app.exe");
        assert_eq!(strip_icon_index(r#""C:\App\app.exe""#), r"C:\App\app.exe");
        assert_eq!(strip_icon_index(r"C:\App\app.exe, -101"), r"C:\App\app.exe");
        assert_eq!(strip_icon_index(r"C:\A,B\app.exe"), r"C:\A,B\app.exe");
        assert_eq!(strip_icon_index(r"C:\App\app.exe"), r"C:\App\app.exe");
    }

    #[test]
    fn a_quoted_icon_with_an_index_loses_both() {
        assert_eq!(strip_icon_index(r#""C:\App\app.exe",0"#), r"C:\App\app.exe");
        assert_eq!(
            strip_icon_index(r#" "C:\App\app.exe" , -3 "#),
            r"C:\App\app.exe"
        );
        assert_eq!(strip_icon_index(r#""C:\A,B\app.exe""#), r"C:\A,B\app.exe");
        assert_eq!(strip_icon_index(r#""C:\A,B\app.exe",1"#), r"C:\A,B\app.exe");
    }

    #[test]
    fn relative_programs_are_not_trusted() {
        assert_eq!(exe_of_command(r"tools\unins000.exe /S"), None);
        assert_eq!(exe_of_command(r#""tools\unins000.exe" /S"#), None);
        assert_eq!(exe_of_command("no program here"), None);
    }

    #[test]
    fn a_missing_relative_file_is_reported_as_missing() {
        let reason = missing_reason(std::path::Path::new("timberstat-test-gone.exe")).unwrap();
        assert!(reason.starts_with("The uninstaller is missing"), "{reason}");
    }

    #[cfg(windows)]
    #[test]
    fn an_absolute_display_icon_is_preferred() {
        let app = from_registry_fields(
            Hive::LocalMachine,
            key(),
            &fields(&[
                ("DisplayName", "Tool"),
                ("UninstallString", r"C:\Tools\Tool\unins000.exe"),
                ("DisplayIcon", r"C:\Tools\Tool\tool.exe,0"),
            ]),
        )
        .unwrap();
        assert_eq!(
            app.icon_source,
            Some(PathBuf::from(r"C:\Tools\Tool\tool.exe"))
        );

        // A relative icon is ignored in favor of the uninstaller.
        let relative = from_registry_fields(
            Hive::LocalMachine,
            key(),
            &fields(&[
                ("DisplayName", "Tool"),
                ("UninstallString", r"C:\Tools\Tool\unins000.exe"),
                ("DisplayIcon", "tool.exe,0"),
            ]),
        )
        .unwrap();
        assert_eq!(
            relative.icon_source,
            Some(PathBuf::from(r"C:\Tools\Tool\unins000.exe"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_unplugged_drive_is_named_in_the_reason() {
        let free = ('D'..='Z')
            .rev()
            .find(|letter| !PathBuf::from(format!("{letter}:\\")).exists())
            .expect("a free drive letter");
        let reason =
            missing_reason(&PathBuf::from(format!(r"{free}:\Tools\unins000.exe"))).unwrap();
        assert_eq!(
            reason,
            format!("Drive {free}: is not connected, so its uninstaller cannot run.")
        );
    }
}
