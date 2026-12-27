//! Native Explorer folder chooser. Windows only.

use std::path::PathBuf;

/// Opens the Windows folder browse dialog and returns the chosen folder, or `None` when
/// cancelled. Runs on its own single-threaded COM apartment so the caller's thread apartment
/// does not matter.
#[cfg(windows)]
pub fn pick_folder(_initial: Option<&std::path::Path>) -> Option<PathBuf> {
    std::thread::spawn(pick_folder_sta).join().ok().flatten()
}

#[cfg(windows)]
fn pick_folder_sta() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::{
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        },
        UI::{
            Shell::{
                BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
                SHBrowseForFolderW, SHGetPathFromIDListW,
            },
            WindowsAndMessaging::GetForegroundWindow,
        },
    };

    let mut title: Vec<u16> = "Select a folder to leave out".encode_utf16().collect();
    title.push(0);
    // SAFETY: the title is a live NUL-terminated wide string; the dialog fills a PIDL that is
    // freed with CoTaskMemFree, and the path buffer is owned by this frame.
    unsafe {
        let hr = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.hwndOwner = GetForegroundWindow();
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            if hr >= 0 {
                CoUninitialize();
            }
            return None;
        }
        let mut buffer = vec![0u16; 1024];
        let ok = SHGetPathFromIDListW(pidl, buffer.as_mut_ptr());
        CoTaskMemFree(pidl.cast());
        if hr >= 0 {
            CoUninitialize();
        }
        if ok == 0 {
            return None;
        }
        let len = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len]));
        path.is_dir().then_some(path)
    }
}

#[cfg(not(windows))]
#[allow(dead_code)]
fn unused(_: &std::ffi::OsStr) -> Vec<u16> {
    Vec::new()
}
