//! Opens a folder in the system file manager.

use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

/// Opens Explorer with `path` selected inside its folder. Windows only; other systems open
/// the containing folder.
pub fn select_in_folder(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut select = std::ffi::OsString::from("/select,");
        select.push(path.as_os_str());
        Command::new("explorer.exe")
            .arg(select)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }
    #[cfg(not(windows))]
    {
        let folder = path.parent().unwrap_or(path);
        open_folder(folder)?;
    }
    Ok(())
}

/// Whether the "Open with" chooser exists on this system. Windows only.
pub const OPEN_WITH_SUPPORTED: bool = cfg!(windows);

/// Opens a file with its associated application. Windows: `explorer.exe <file>`
/// launches the default handler with no console window. The child is not waited for.
pub fn open_file(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("explorer.exe")
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    Command::new("open").arg(path).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}

/// Shows the Windows "Open with" chooser for a file. Windows only; elsewhere this
/// returns `Unsupported` and the menu does not offer the action.
pub fn open_with(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("rundll32.exe")
            .arg("shell32.dll,OpenAs_RunDLL")
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Open with is available on Windows only",
        ))
    }
}

/// Creates `path` if needed and opens it. The child process is not waited for.
pub fn open_folder(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("explorer.exe")
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    Command::new("open").arg(path).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}

/// Opens the system folder chooser and returns the selected folder, or `None` when cancelled.
///
/// Windows uses the Explorer folder browse dialog on its own single-threaded COM apartment;
/// Linux tries zenity then kdialog; macOS uses the Finder chooser through osascript.
pub fn pick_folder(initial: Option<&Path>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        timberstat_diskprobe::pick_folder(initial)
    }
    #[cfg(target_os = "macos")]
    {
        let mut script = String::from(
            "POSIX path of (choose folder with prompt \"Select a folder to leave out\"",
        );
        if let Some(initial) = initial {
            script.push_str(&format!(
                " default location (POSIX file \"{}\")",
                initial.display().to_string().replace('"', "\\\"")
            ));
        }
        script.push(')');
        let output = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let chosen = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!chosen.is_empty()).then(|| PathBuf::from(chosen))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        pick_folder_linux(initial)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn pick_folder_linux(initial: Option<&Path>) -> Option<PathBuf> {
    let initial_text = initial.map(|path| path.display().to_string());
    let mut zenity = Command::new("zenity");
    zenity
        .arg("--file-selection")
        .arg("--directory")
        .arg("--title=Select a folder to leave out");
    if let Some(text) = initial_text.as_deref() {
        zenity.arg(format!("--filename={text}/"));
    }
    if let Ok(output) = zenity.output()
        && output.status.success()
    {
        let chosen = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !chosen.is_empty() {
            return Some(PathBuf::from(chosen));
        }
    }
    let mut kdialog = Command::new("kdialog");
    kdialog
        .arg("--title")
        .arg("Select a folder to leave out")
        .arg("--getexistingdirectory")
        .arg(initial_text.as_deref().unwrap_or("."));
    let output = kdialog.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let chosen = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!chosen.is_empty()).then(|| PathBuf::from(chosen))
}
