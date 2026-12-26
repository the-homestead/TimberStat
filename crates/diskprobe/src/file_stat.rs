//! Small file metadata queries used when refreshing a few changed files.

use std::{io, path::Path};

/// Bytes actually allocated on disk for `path` (its compressed size on NTFS).
#[cfg(windows)]
pub fn allocated_size(path: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::SetLastError;
    use windows_sys::Win32::Storage::FileSystem::GetCompressedFileSizeW;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut high: u32 = 0;
    // SAFETY: `wide` is NUL-terminated and outlives the call; `high` is a live u32.
    let low = unsafe {
        SetLastError(0);
        GetCompressedFileSizeW(wide.as_ptr(), &mut high)
    };
    let error = io::Error::last_os_error();
    if low == u32::MAX && error.raw_os_error() != Some(0) {
        return Err(error);
    }
    Ok((u64::from(high) << 32) | u64::from(low))
}

#[cfg(not(windows))]
pub fn allocated_size(_path: &Path) -> io::Result<u64> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "allocated size is only available on Windows",
    ))
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn a_written_file_has_allocated_bytes() {
        let path = std::env::temp_dir().join(format!("allocated-size-{}", std::process::id()));
        std::fs::write(&path, b"hello world").unwrap();
        let size = super::allocated_size(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(size >= 11);
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let path =
            std::env::temp_dir().join(format!("missing-allocated-size-{}-xyz", std::process::id()));
        assert!(super::allocated_size(&path).is_err());
    }
}
