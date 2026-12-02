//! Acting on the scan: running the vendor's uninstaller and waiting for it, removing a Store
//! package, and deleting the leftovers the user ticked.
//!
//! Files go to the Recycle Bin. A registry key is exported to a `.reg` file in the backup folder
//! first, and is only deleted if that export succeeded. Keys that need administrator rights are
//! removed by an elevated copy of TimberStat (see [`crate::elevated`]), after one UAC prompt.
//! Every deletion is checked against [`check_deletable`] first. Each item gets its own result, so
//! a partial run is never reported as a full one.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::sync::atomic::Ordering;
#[cfg(windows)]
use std::time::{Duration, Instant};

use crate::app::{Hive, InstalledApp, Source};
use crate::elevated::Work;
use crate::leftovers::{Leftover, Target, hive_name};
use crate::safety::{Roots, check_deletable};

/// Outcome of a removal run. `failed` lists what was not removed and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoveReport {
    pub removed: Vec<String>,
    pub failed: Vec<(String, String)>,
}

impl RemoveReport {
    pub fn is_complete(&self) -> bool {
        self.failed.is_empty()
    }

    /// One line for the status area.
    pub fn summary(&self) -> String {
        match (self.removed.len(), self.failed.len()) {
            (removed, 0) => format!("Removed {removed} item(s)."),
            (removed, failed) => {
                format!("Removed {removed} item(s); {failed} could not be removed.")
            }
        }
    }
}

/// Where `.reg` backups are written: `%LOCALAPPDATA%\TimberStat\uninstall-backups`.
pub fn backup_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("TimberStat")
        .join("uninstall-backups")
}

/// The command to run for an uninstall. MSI front-ends are written `msiexec /I{GUID}` for
/// install and repair; the uninstall verb is `/X`.
pub fn uninstall_invocation(command: &str) -> String {
    let lower = command.to_ascii_lowercase();
    match (lower.contains("msiexec"), lower.find("/i{")) {
        (true, Some(pos)) => format!("{}/X{}", &command[..pos], &command[pos + 2..]),
        _ => command.to_string(),
    }
}

/// What to watch after an uninstaller returns: the folder it runs from, and its own image name.
/// `None` for MSI uninstalls: they run under `cmd`, which already waits for `msiexec`, and a
/// watch on Windows Installer would also catch unrelated installs.
pub fn watch_scope(command: &str) -> Option<(Option<PathBuf>, Option<String>)> {
    if command.to_ascii_lowercase().contains("msiexec") {
        return None;
    }
    let exe = crate::app::exe_of_command(command)?;
    Some((
        exe.parent().map(PathBuf::from),
        exe.file_name().map(|n| n.to_string_lossy().into_owned()),
    ))
}

/// Runs the program's own uninstaller and waits until it has finished. Returns the exit code.
/// `progress` gets a short status line while waiting; setting `skip` ends the wait at once.
/// `quiet` prefers the silent command when the vendor provides one.
///
/// The exit code alone says little: NSIS uninstallers copy themselves to %TEMP% and exit, and
/// launchers such as Steam hand the work to a client that keeps running. So the wait ends when
/// the program is no longer registered: its Uninstall key is gone, or has lost its name or
/// uninstall command (Steam empties the key rather than deleting it). Processes that run from
/// the uninstaller's folder are shown while waiting; ones that were already running before the
/// uninstall started (the Steam client) are ignored. Gives up after an hour.
///
/// Store apps are not run this way; see [`remove_store_app`].
pub fn run_uninstaller(
    app: &InstalledApp,
    quiet: bool,
    progress: &dyn Fn(&str),
    skip: &AtomicBool,
) -> Result<i32, String> {
    if app.is_store_app() {
        return Err("Store apps are removed with remove_store_app".to_string());
    }
    let (first, second) = if quiet {
        (&app.quiet_uninstall_command, &app.uninstall_command)
    } else {
        (&app.uninstall_command, &app.quiet_uninstall_command)
    };
    let command = first
        .as_ref()
        .or(second.as_ref())
        .ok_or_else(|| "This program has no uninstall command.".to_string())?;
    // A stale entry (its drive removed, or its folder deleted by hand) has nothing to run, and
    // nothing would ever remove its registry entry, so fail now instead of waiting.
    if let Some(reason) = app.missing_uninstaller() {
        return Err(reason);
    }
    let scope = watch_scope(command);
    progress("Running the uninstaller…");
    let before: HashSet<u32> = processes()
        .unwrap_or_default()
        .into_iter()
        .map(|process| process.pid)
        .collect();
    let code = run_shell(&uninstall_invocation(command))?;
    // MSI uninstalls run under cmd, which has already waited for msiexec.
    if let Some((folder, image)) = scope {
        let key = match &app.source {
            Source::Registry { hive, key } => Some((*hive, key.as_str())),
            Source::StoreApp { .. } => None,
        };
        let watch = Watch {
            name: &app.name,
            key,
            folder: folder.as_deref(),
            image: image.as_deref(),
            before: &before,
        };
        wait_for_uninstall(&watch, progress, skip);
    }
    Ok(code)
}

/// What the wait after an uninstaller looks at.
struct Watch<'a> {
    name: &'a str,
    /// The program's Uninstall key. Its removal (or emptying) is the sign the uninstall is done.
    key: Option<(Hive, &'a str)>,
    folder: Option<&'a Path>,
    image: Option<&'a str>,
    /// Processes running before the uninstall started. They are not part of it.
    before: &'a HashSet<u32>,
}

/// How long nothing from the uninstaller's folder may run before the uninstall counts as done.
/// Used only when there is no Uninstall key to watch.
#[cfg(windows)]
const QUIET_PERIOD: Duration = Duration::from_secs(5);

/// Polls until the program is no longer registered, the user skips, or an hour passes. Without a
/// key to watch, it waits for the uninstaller's own processes to go quiet instead.
#[cfg(windows)]
fn wait_for_uninstall(watch: &Watch, progress: &dyn Fn(&str), skip: &AtomicBool) {
    let deadline = Instant::now() + Duration::from_secs(60 * 60);
    let mut quiet_since: Option<Instant> = None;
    loop {
        if skip.load(Ordering::Relaxed) {
            return;
        }
        if let Some((hive, key)) = watch.key
            && !still_registered(hive, key)
        {
            // Give the uninstaller a moment to finish deleting files after its last registry step.
            progress("Finishing up…");
            std::thread::sleep(Duration::from_secs(2));
            return;
        }
        let busy = processes().map(|list| started_by_uninstall(&list, watch));
        match (watch.key, busy) {
            (Some(_), Some(busy)) if !busy.is_empty() => {
                progress(&format!("Waiting for {} to finish…", busy.join(", ")));
            }
            (Some(_), _) => progress(&format!(
                "Waiting for {} to be removed. Finish or confirm the uninstall in its own window; \
                 if you cancelled it, choose Skip waiting.",
                watch.name
            )),
            // No key and no process list: nothing to wait on.
            (None, None) => return,
            (None, Some(busy)) if busy.is_empty() => {
                let since = *quiet_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= QUIET_PERIOD {
                    return;
                }
                progress("Finishing up…");
            }
            (None, Some(busy)) => {
                quiet_since = None;
                progress(&format!("Waiting for {} to finish…", busy.join(", ")));
            }
        }
        if Instant::now() > deadline {
            return;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(not(windows))]
fn wait_for_uninstall(_watch: &Watch, _progress: &dyn Fn(&str), _skip: &AtomicBool) {}

/// True while the Uninstall key exists and still names a program with an uninstall command,
/// which is what the program list requires to show it.
#[cfg(windows)]
fn still_registered(hive: Hive, key: &str) -> bool {
    use winreg::enums::KEY_READ;
    let Ok(opened) = predef(hive).open_subkey_with_flags(key, KEY_READ) else {
        return false;
    };
    let filled = |name: &str| {
        opened
            .get_value::<String, _>(name)
            .is_ok_and(|text| !text.trim().is_empty())
    };
    filled("DisplayName") && (filled("UninstallString") || filled("QuietUninstallString"))
}

/// One running process.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Process {
    pid: u32,
    name: String,
    path: String,
}

/// Every running process, or `None` when the list cannot be read.
#[cfg(windows)]
fn processes() -> Option<Vec<Process>> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = "Get-CimInstance Win32_Process | ForEach-Object { \
                  [string]$_.ProcessId + \"`t\" + $_.Name + \"`t\" + $_.ExecutablePath }";
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(parse_processes(&String::from_utf8_lossy(&output.stdout)))
}

#[cfg(not(windows))]
fn processes() -> Option<Vec<Process>> {
    None
}

/// Parses `pid<TAB>name<TAB>path` lines. Lines without a numeric pid or a name are skipped.
fn parse_processes(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let pid = parts.next()?.trim().parse().ok()?;
            let name = parts.next()?.trim().to_string();
            let path = parts.next().unwrap_or("").trim().to_string();
            (!name.is_empty()).then_some(Process { pid, name, path })
        })
        .collect()
}

/// Names of processes that started after the uninstall began and run from the uninstaller's
/// folder or under its image name. Each name is listed once.
fn started_by_uninstall(list: &[Process], watch: &Watch) -> Vec<String> {
    let folder = watch.folder.map(|f| {
        let mut text = f.to_string_lossy().to_ascii_lowercase();
        if !text.ends_with('\\') {
            text.push('\\');
        }
        text
    });
    let mut names: Vec<String> = Vec::new();
    for process in list {
        if watch.before.contains(&process.pid) {
            continue;
        }
        let by_image = watch
            .image
            .is_some_and(|image| image.eq_ignore_ascii_case(&process.name));
        let by_folder = folder
            .as_deref()
            .is_some_and(|f| process.path.to_ascii_lowercase().starts_with(f));
        if (by_image || by_folder) && !names.iter().any(|n| n.eq_ignore_ascii_case(&process.name)) {
            names.push(process.name.clone());
        }
    }
    names
}

/// Removes a Store package for the current user, by package full name.
pub fn remove_store_app(package_full_name: &str) -> Result<(), String> {
    let safe = !package_full_name.is_empty()
        && package_full_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '~'));
    if !safe {
        return Err(
            "The package name has characters TimberStat will not pass to PowerShell.".to_string(),
        );
    }
    powershell(&format!(
        "Remove-AppxPackage -Package '{package_full_name}'"
    ))
    .map(|_| ())
}

/// Removes every item in `items` that is still present. Files go to the Recycle Bin; registry
/// keys are backed up to `backup` and then deleted. Keys that need administrator rights are
/// collected and removed in one elevated run, after one UAC prompt. Items already gone count as
/// done.
pub fn delete_leftovers(items: &[Leftover], roots: &Roots, backup: &Path) -> RemoveReport {
    let mut report = RemoveReport::default();
    let mut elevate: Vec<(String, Work)> = Vec::new();
    for item in items {
        let label = item.display_path();
        match &item.target {
            Target::Path(path) => {
                if !path.exists() {
                    continue;
                }
                if let Err(reason) = check_deletable(path, roots) {
                    report.failed.push((label, reason));
                    continue;
                }
                match trash::delete(path) {
                    Ok(()) => report.removed.push(label),
                    // Access denied (typically Program Files): retry in the elevated run, which
                    // applies the same protection check. Other failures are reported as they are.
                    Err(error) if is_access_denied(&error.to_string()) => {
                        elevate.push((label, Work::File(path.clone())));
                    }
                    Err(error) => report.failed.push((label, error.to_string())),
                }
            }
            Target::Registry { hive, key, value } => {
                if !registry_present(*hive, key, value.as_deref()) {
                    continue;
                }
                let outcome = match check_registry_key(key) {
                    Ok(()) => delete_registry(*hive, key, value.as_deref(), backup),
                    Err(reason) => Err(RegError::Other(reason)),
                };
                match outcome {
                    Ok(()) => report.removed.push(label),
                    Err(RegError::Denied) => {
                        elevate.push((
                            label,
                            Work::Registry {
                                hive: *hive,
                                key: key.clone(),
                                value: value.clone(),
                            },
                        ));
                    }
                    Err(RegError::Other(reason)) => report.failed.push((label, reason)),
                }
            }
        }
    }
    if !elevate.is_empty() {
        for (label, result) in crate::elevated::delete_elevated(&elevate, backup) {
            record(&mut report, label, result);
        }
    }
    report
}

fn record(report: &mut RemoveReport, label: String, result: Result<(), String>) {
    match result {
        Ok(()) => report.removed.push(label),
        Err(reason) => report.failed.push((label, reason)),
    }
}

/// True when a trash error says the normal user may not delete the item.
fn is_access_denied(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("access") || text.contains("denied") || text.contains("0x80270021")
}

/// Registry keys under these paths are never deleted, whatever a scan reports.
const PROTECTED_KEYS: &[&str] = &[
    "software",
    "software\\microsoft",
    "software\\wow6432node",
    "software\\classes",
    "software\\microsoft\\windows",
    "software\\microsoft\\windows nt",
    "software\\microsoft\\windows\\currentversion",
];

/// A registry path TimberStat will touch: at least two components, not one of the shared
/// roots above, and no characters that would break the elevated helper's argument format.
pub(crate) fn check_registry_key(key: &str) -> Result<(), String> {
    let folded = key.trim_matches('\\').to_lowercase();
    if key.contains('|') || key.contains('"') {
        return Err("registry key name has characters TimberStat will not handle".to_string());
    }
    if folded.split('\\').count() < 2 || PROTECTED_KEYS.contains(&folded.as_str()) {
        return Err("protected registry location; TimberStat will not delete it".to_string());
    }
    Ok(())
}

/// Why a registry deletion did not happen. `Denied` means administrator rights would help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RegError {
    Denied,
    Other(String),
}

impl From<String> for RegError {
    fn from(text: String) -> Self {
        RegError::Other(text)
    }
}

fn run_shell(command: &str) -> Result<i32, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let status = Command::new("cmd")
            .raw_arg(format!("/S /C \"{command}\""))
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|error| error.to_string())?;
        Ok(status.code().unwrap_or(-1))
    }
    #[cfg(not(windows))]
    {
        let _ = command;
        Err("Uninstalling programs is only supported on Windows.".to_string())
    }
}

/// Runs a PowerShell script and returns its standard output.
#[cfg(windows)]
pub(crate) fn powershell(script: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

#[cfg(not(windows))]
pub(crate) fn powershell(_script: &str) -> Result<String, String> {
    Err("PowerShell is only available on Windows.".to_string())
}

#[cfg(windows)]
pub(crate) fn predef(hive: Hive) -> winreg::RegKey {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    winreg::RegKey::predef(match hive {
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
        Hive::CurrentUser => HKEY_CURRENT_USER,
    })
}

#[cfg(windows)]
fn registry_present(hive: Hive, key: &str, value: Option<&str>) -> bool {
    use winreg::enums::KEY_READ;
    match predef(hive).open_subkey_with_flags(key, KEY_READ) {
        Ok(opened) => match value {
            Some(name) => opened.get_raw_value(name).is_ok(),
            None => true,
        },
        Err(_) => false,
    }
}

#[cfg(not(windows))]
fn registry_present(_hive: Hive, _key: &str, _value: Option<&str>) -> bool {
    false
}

/// Exports the key, then deletes it (or one value in it). A failed export stops the deletion, so
/// a removed key can always be restored from its backup.
#[cfg(windows)]
pub(crate) fn delete_registry(
    hive: Hive,
    key: &str,
    value: Option<&str>,
    backup: &Path,
) -> Result<(), RegError> {
    use winreg::enums::KEY_WRITE;
    export_backup(hive, key, backup)?;
    let result = match value {
        Some(name) => predef(hive)
            .open_subkey_with_flags(key, KEY_WRITE)
            .and_then(|opened| opened.delete_value(name)),
        None => predef(hive).delete_subkey_all(key),
    };
    result.map_err(|error| {
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            RegError::Denied
        } else {
            RegError::Other(error.to_string())
        }
    })
}

#[cfg(not(windows))]
pub(crate) fn delete_registry(
    _hive: Hive,
    _key: &str,
    _value: Option<&str>,
    _backup: &Path,
) -> Result<(), RegError> {
    Err(RegError::Other(
        "Registry cleanup is only supported on Windows.".to_string(),
    ))
}

/// Exports the key to a `.reg` file in `backup`. Returns the file path.
#[cfg(windows)]
pub(crate) fn export_backup(hive: Hive, key: &str, backup: &Path) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    use std::time::{SystemTime, UNIX_EPOCH};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    std::fs::create_dir_all(backup).map_err(|error| format!("backup folder: {error}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let safe: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(80)
        .collect();
    let file = backup.join(format!("{stamp}-{safe}.reg"));
    let source = format!("{}\\{key}", hive_name(hive));
    let output = Command::new("reg")
        .arg("export")
        .arg(&source)
        .arg(&file)
        .arg("/y")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| format!("backup failed: {error}"))?;
    if output.status.success() {
        Ok(file)
    } else {
        Err(format!(
            "backup failed, key kept: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msi_uninstall_uses_the_x_verb() {
        assert_eq!(
            uninstall_invocation("MsiExec.exe /I{1234-AB}"),
            "MsiExec.exe /X{1234-AB}"
        );
        assert_eq!(
            uninstall_invocation("msiexec /i{ABC} /qn"),
            "msiexec /X{ABC} /qn"
        );
    }

    #[test]
    fn non_msi_commands_pass_through_unchanged() {
        let command = r#""C:\Tools\unins000.exe" /i"#;
        assert_eq!(uninstall_invocation(command), command);
    }

    #[test]
    fn msi_uninstall_watches_nothing_extra() {
        assert!(watch_scope("MsiExec.exe /X{ABC}").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn program_uninstaller_is_watched_by_folder_and_image() {
        assert_eq!(
            watch_scope(r#""C:\Tools\Widget\unins000.exe" /SILENT"#),
            Some((
                Some(PathBuf::from(r"C:\Tools\Widget")),
                Some("unins000.exe".to_string())
            ))
        );
    }

    #[test]
    fn process_lines_parse_and_bad_lines_are_skipped() {
        let text = "4\tSystem\t\n812\tsteam.exe\tC:\\Steam\\steam.exe\nx\tbad.exe\tC:\\b\n9\t\t\n";
        let list = parse_processes(text);
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].pid, 812);
        assert_eq!(list[1].name, "steam.exe");
        assert_eq!(list[1].path, r"C:\Steam\steam.exe");
    }

    #[test]
    fn processes_running_before_the_uninstall_are_not_waited_on() {
        let list = vec![
            Process {
                pid: 812,
                name: "steam.exe".into(),
                path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            },
            Process {
                pid: 900,
                name: "steamwebhelper.exe".into(),
                path: r"C:\Program Files (x86)\Steam\bin\steamwebhelper.exe".into(),
            },
            Process {
                pid: 950,
                name: "Au_.exe".into(),
                path: r"C:\Users\me\AppData\Local\Temp\~nsu.tmp\Au_.exe".into(),
            },
        ];
        let before: HashSet<u32> = [812].into_iter().collect();
        let watch = Watch {
            name: "Game",
            key: None,
            folder: Some(Path::new(r"C:\Program Files (x86)\Steam")),
            image: Some("steam.exe"),
            before: &before,
        };
        // The Steam client was already running; only the helper it started counts.
        assert_eq!(
            started_by_uninstall(&list, &watch),
            vec!["steamwebhelper.exe"]
        );
    }

    #[test]
    fn store_package_names_are_checked_before_reaching_powershell() {
        assert!(remove_store_app("Bad'; Remove-Item C:\\ -Recurse").is_err());
        assert!(remove_store_app("").is_err());
    }

    #[test]
    fn registry_keys_too_shallow_or_shared_are_refused() {
        assert!(check_registry_key("SOFTWARE").is_err());
        assert!(check_registry_key(r"SOFTWARE\Microsoft").is_err());
        assert!(check_registry_key(r"SOFTWARE\Acme").is_ok());
        assert!(check_registry_key(r"SOFTWARE\Acme\Widget").is_ok());
        assert!(check_registry_key(r"SOFTWARE\Acme|Widget").is_err());
    }

    #[test]
    fn report_summary_names_failures() {
        let report = RemoveReport {
            removed: vec!["a".into()],
            failed: vec![("b".into(), "locked".into())],
        };
        assert!(!report.is_complete());
        assert_eq!(
            report.summary(),
            "Removed 1 item(s); 1 could not be removed."
        );
    }
}
