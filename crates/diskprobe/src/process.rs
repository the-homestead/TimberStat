//! Lists running processes from a Toolhelp snapshot. Docs:
//! <https://learn.microsoft.com/en-us/windows/win32/toolhelp/taking-a-snapshot-and-viewing-processes>.

/// One running process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    /// The program's file name, such as `setup.exe`.
    pub name: String,
    /// The program's full path. Empty for a process this user may not ask about.
    pub path: String,
}

/// Every running process, or `None` when the list cannot be read or off Windows.
pub fn list() -> Option<Vec<Process>> {
    #[cfg(windows)]
    {
        imp::list()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::Process;
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };

    /// Longest path Windows returns, in UTF-16 units.
    const MAX_PATH_UNITS: usize = 32_768;

    /// Closes the handle when dropped.
    struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle was returned valid by the call that made this value, and
            // nothing else closes it.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn list() -> Option<Vec<Process>> {
        // SAFETY: takes no pointers; the returned handle is checked and owned below.
        let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let snapshot = Owned(handle);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut buffer = vec![0u16; MAX_PATH_UNITS];
        let mut found = Vec::new();
        // SAFETY: the snapshot handle is open, and `entry` is a live struct with `dwSize` set.
        let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
        while more {
            let name = &entry.szExeFile;
            let end = name.iter().position(|&unit| unit == 0);
            found.push(Process {
                pid: entry.th32ProcessID,
                name: String::from_utf16_lossy(&name[..end.unwrap_or(name.len())]),
                path: path_of(entry.th32ProcessID, &mut buffer).unwrap_or_default(),
            });
            // SAFETY: as for the first call.
            more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
        }
        (!found.is_empty()).then_some(found)
    }

    fn path_of(pid: u32, buffer: &mut [u16]) -> Option<String> {
        // SAFETY: takes no pointers; a null handle means the process may not be opened.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let process = Owned(handle);
        let mut len = u32::try_from(buffer.len()).ok()?;
        // SAFETY: the handle is open, `buffer` holds `len` units, and `len` is a live local
        // that receives the number written.
        let ok = unsafe {
            QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut len)
        };
        (ok != 0).then(|| String::from_utf16_lossy(&buffer[..len as usize]))
    }
}
