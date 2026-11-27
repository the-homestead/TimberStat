//! Per-file storage facts on Windows: the volume and file identity that lets hard links count
//! once, the hard-link count, and the on-disk allocation (compression and sparse holes included).
//!
//! The file is opened with `FILE_READ_ATTRIBUTES` only and without following a reparse point, so
//! no file data is read and no cloud placeholder is hydrated. Docs:
//! <https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle>
//! and <https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getcompressedfilesizew>.

use std::io;
use std::path::Path;

/// Facts about one file, read from the Windows file system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    /// Volume serial number (`dwVolumeSerialNumber`).
    pub volume_serial: u64,
    /// 64-bit file index (`nFileIndexHigh:nFileIndexLow`). Unique per volume while the file exists.
    pub file_index: u64,
    /// Number of hard links to the file (`nNumberOfLinks`).
    pub links: u32,
    /// Bytes of disk space allocated for the file, as `GetCompressedFileSizeW` reports them.
    pub allocated: u64,
}

/// Reads [`FileFacts`] for `path`. The path itself is not followed if it is a reparse point.
///
/// Errors carry the Windows error code. On systems other than Windows this always returns
/// [`io::ErrorKind::Unsupported`].
pub fn file_facts(path: &Path) -> io::Result<FileFacts> {
    imp::file_facts(path)
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE, NO_ERROR,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_ATTRIBUTE_COMPRESSED,
        FILE_ATTRIBUTE_SPARSE_FILE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO, FileStandardInfo,
        GetCompressedFileSizeW, GetFileInformationByHandle, GetFileInformationByHandleEx,
        OPEN_EXISTING,
    };

    use super::FileFacts;

    /// `GetCompressedFileSizeW` returns this on failure when `GetLastError` is not `NO_ERROR`.
    const INVALID_FILE_SIZE: u32 = u32::MAX;

    pub fn file_facts(path: &Path) -> io::Result<FileFacts> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: `wide` is NUL-terminated and outlives the call. Access is attributes only, so
        // no data is read. The reparse-point flag stops the open following a link.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let result = read_open_file(handle, &wide);
        // SAFETY: `handle` came from a successful CreateFileW and is closed exactly once, here.
        unsafe { CloseHandle(handle) };
        result
    }

    /// Reads everything that needs the open handle. The caller closes the handle on every path.
    fn read_open_file(handle: HANDLE, wide: &[u16]) -> io::Result<FileFacts> {
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `handle` is a live handle; `info` is a live, zeroed output structure.
        if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let sparse_or_compressed =
            info.dwFileAttributes & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0;
        let allocated = if sparse_or_compressed {
            compressed_size(wide)?
        } else {
            allocation_size(handle)?
        };
        Ok(FileFacts {
            volume_serial: u64::from(info.dwVolumeSerialNumber),
            file_index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            links: info.nNumberOfLinks,
            allocated,
        })
    }

    /// Allocation of a plain file: `AllocationSize` from `FILE_STANDARD_INFO`, which NTFS
    /// rounds up to whole clusters. `GetCompressedFileSizeW` is not used here because it
    /// returns the logical size for files that are neither compressed nor sparse.
    fn allocation_size(handle: HANDLE) -> io::Result<u64> {
        let mut standard: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
        let size = u32::try_from(std::mem::size_of::<FILE_STANDARD_INFO>())
            .map_err(|_| io::Error::other("FILE_STANDARD_INFO larger than u32"))?;
        // SAFETY: `handle` is live; `standard` is a live output structure of exactly `size` bytes.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                size,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        u64::try_from(standard.AllocationSize)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "negative allocation size"))
    }

    /// Bytes actually stored for a compressed or sparse file (holes and compression excluded).
    fn compressed_size(wide: &[u16]) -> io::Result<u64> {
        let mut high: u32 = 0;
        // SAFETY: `wide` is NUL-terminated and outlives the call; `high` is a live u32 local.
        let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
        if low == INVALID_FILE_SIZE {
            // SAFETY: reads the calling thread's last-error value; no pointers involved.
            let code = unsafe { GetLastError() };
            if code != NO_ERROR {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
        Ok((u64::from(high) << 32) | u64::from(low))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::path::Path;

    use super::FileFacts;

    pub fn file_facts(_path: &Path) -> io::Result<FileFacts> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "file facts are read on Windows only",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::file_facts;

    #[cfg(windows)]
    #[test]
    fn hard_link_shares_identity_and_reports_two_links() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        std::fs::write(&a, vec![7u8; 10_000]).unwrap();
        std::fs::hard_link(&a, &b).unwrap();

        let fa = file_facts(&a).unwrap();
        let fb = file_facts(&b).unwrap();
        assert_eq!(fa.volume_serial, fb.volume_serial);
        assert_eq!(fa.file_index, fb.file_index);
        assert_eq!(fa.links, 2);
        assert_eq!(
            fa.allocated, fb.allocated,
            "both names report the same storage"
        );
    }

    #[cfg(windows)]
    #[test]
    fn distinct_files_have_distinct_identity() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        std::fs::write(&a, b"one").unwrap();
        std::fs::write(&b, b"two").unwrap();
        let fa = file_facts(&a).unwrap();
        let fb = file_facts(&b).unwrap();
        assert_ne!(
            (fa.volume_serial, fa.file_index),
            (fb.volume_serial, fb.file_index)
        );
        assert_eq!(fa.links, 1);
    }

    #[cfg(windows)]
    #[test]
    fn missing_file_is_an_error_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        assert!(file_facts(&dir.path().join("absent.bin")).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn other_platforms_report_unsupported() {
        let error = file_facts(std::path::Path::new("/")).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    }
}
