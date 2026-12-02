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
