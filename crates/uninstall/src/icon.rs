//! The icon a program shows in lists: the shell icon of its executable, as PNG bytes.

use crate::app::InstalledApp;

/// PNG bytes for `app`'s icon, or `None` when it has no executable or the file has no icon.
pub fn app_icon_png(app: &InstalledApp) -> Option<Vec<u8>> {
    let path = app.icon_source.as_ref()?;
    if !path.is_file() {
        return None;
    }
    timberstat_diskprobe::icon::shell_icon_png(path)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::app::Source;

    fn with_icon(icon: Option<PathBuf>) -> InstalledApp {
        InstalledApp {
            name: "Widget".into(),
            publisher: String::new(),
            version: String::new(),
            install_location: None,
            uninstall_command: None,
            quiet_uninstall_command: None,
            icon_source: icon,
            estimated_size_kib: None,
            install_date: None,
            store_title: None,
            source: Source::StoreApp {
                package_full_name: "x".into(),
            },
        }
    }

    #[test]
    fn no_icon_without_a_file() {
        assert!(app_icon_png(&with_icon(None)).is_none());
        assert!(
            app_icon_png(&with_icon(Some(std::env::temp_dir()))).is_none(),
            "a folder"
        );
        let missing = std::env::temp_dir().join("timberstat-test-no-such-icon.exe");
        assert!(app_icon_png(&with_icon(Some(missing))).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_program_file_gives_png_bytes() {
        let system = std::env::var_os("SYSTEMROOT").map(PathBuf::from).unwrap();
        let png = app_icon_png(&with_icon(Some(system.join("notepad.exe")))).expect("icon");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }
}
