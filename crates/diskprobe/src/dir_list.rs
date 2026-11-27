//! Bulk directory listing on Windows: one handle per folder, entries read in 64 KiB batches with
//! `GetFileInformationByHandleEx(FileIdExtdDirectoryInfo)`. Each entry carries its size, on-disk
//! allocation, modified time, attributes, reparse tag and 128-bit file ID, so the walk never opens
//! a file. Paths are passed with the `\\?\` prefix, so folders deeper than `MAX_PATH` list too.
//!
//! Docs:
//! <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex>
//! and <https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_extd_dir_info>.

use std::{ffi::OsString, io, path::Path};

/// One entry of a folder, as the file system reports it in the listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub name: OsString,
    /// Raw `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
    /// Reparse tag; meaningful only when the reparse-point attribute is set.
    pub reparse_tag: u32,
    /// Logical size in bytes (`EndOfFile`).
    pub size: u64,
    /// Bytes allocated on disk (`AllocationSize`).
    pub allocated: u64,
    /// Last write time in seconds since the Unix epoch. `None` when the file system has none.
    pub modified_unix_secs: Option<i64>,
    /// File ID, unique per volume while the file exists. Shared by every hard link to a file.
    pub file_id: u64,
}

/// `FILE_ATTRIBUTE_DIRECTORY`.
pub const ATTRIBUTE_DIRECTORY: u32 = 0x10;
/// `FILE_ATTRIBUTE_REPARSE_POINT`.
pub const ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// `FILE_ATTRIBUTE_READONLY`.
pub const ATTRIBUTE_READONLY: u32 = 0x1;
/// `IO_REPARSE_TAG_SYMLINK` and `IO_REPARSE_TAG_MOUNT_POINT` (junctions and volume mount
/// points): <https://learn.microsoft.com/en-us/windows/win32/fileio/reparse-point-tags>.
const LINK_TAGS: [u32; 2] = [0xA000_000C, 0xA000_0003];

impl DirEntryInfo {
    /// A symbolic link, junction or mount point: an entry the walk records but never enters.
    /// Other reparse points (cloud placeholders, dedup) read as their plain file or folder,
    /// the same rule `std::fs` uses.
    pub fn is_link(&self) -> bool {
        self.attributes & ATTRIBUTE_REPARSE_POINT != 0 && LINK_TAGS.contains(&self.reparse_tag)
    }

    pub fn is_dir(&self) -> bool {
        self.attributes & ATTRIBUTE_DIRECTORY != 0 && !self.is_link()
    }
}

/// Lists `dir`, calling `each` for every entry except `.` and `..`.
///
/// Returns [`io::ErrorKind::Unsupported`] when the file system cannot answer this listing (for
/// example FAT and exFAT); the caller then lists the folder another way.
pub fn read_dir(dir: &Path, each: impl FnMut(DirEntryInfo)) -> io::Result<()> {
    imp::read_dir(dir, each)
}

/// The serial number of the volume holding `path`, which with a file ID names a file uniquely.
pub fn volume_serial(path: &Path) -> io::Result<u64> {
    imp::volume_serial(path)
}

/// `path` with the `\\?\` prefix, so Windows does not cut it at `MAX_PATH`. Forward slashes are
/// turned into backslashes, because the prefix turns off that conversion.
#[cfg_attr(not(windows), allow(dead_code))]
fn verbatim(path: &Path) -> Vec<u16> {
    let text = path.as_os_str().to_string_lossy().replace('/', "\\");
    let prefixed = if text.starts_with(r"\\?\") {
        text
    } else if let Some(share) = text.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{share}")
    } else {
        format!(r"\\?\{text}")
    };
    prefixed.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Seconds since the Unix epoch for a `FILETIME` value (100 ns ticks since 1601).
#[cfg_attr(not(windows), allow(dead_code))]
fn filetime_to_unix(ticks: i64) -> Option<i64> {
    const EPOCH_DIFFERENCE: i64 = 116_444_736_000_000_000;
    (ticks > 0).then(|| (ticks - EPOCH_DIFFERENCE).div_euclid(10_000_000))
}

#[cfg(windows)]
mod imp {
    use std::{
        ffi::OsString,
        io,
        os::windows::ffi::OsStringExt,
        path::Path,
        ptr::{null, null_mut},
    };

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES,
        ERROR_NOT_SUPPORTED, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_EXTD_DIR_INFO, FILE_LIST_DIRECTORY,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdExtdDirectoryInfo,
        GetFileInformationByHandleEx, GetVolumeInformationByHandleW, OPEN_EXISTING,
    };

    use super::{DirEntryInfo, filetime_to_unix, verbatim};

    /// Bytes per listing call. Room for several hundred entries, so a folder is one or two calls.
    const BATCH_BYTES: usize = 64 * 1024;

    /// Closes the handle when the listing ends, on every path.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful CreateFileW and is closed once, here.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open_dir(dir: &Path) -> io::Result<Handle> {
        let wide = verbatim(dir);
        // SAFETY: `wide` is NUL-terminated and outlives the call. Backup semantics are what lets
        // CreateFileW open a folder; only listing access is asked for.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(Handle(handle))
    }

    pub fn read_dir(dir: &Path, mut each: impl FnMut(DirEntryInfo)) -> io::Result<()> {
        let handle = open_dir(dir)?;
        // u64 storage keeps the buffer 8-byte aligned, which FILE_ID_EXTD_DIR_INFO requires.
        let mut buffer = vec![0u64; BATCH_BYTES / 8];
        let size = u32::try_from(BATCH_BYTES).map_err(io::Error::other)?;
        let mut first = true;
        loop {
            // SAFETY: the handle is live and `buffer` is a live, aligned region of `size` bytes.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    handle.0,
                    FileIdExtdDirectoryInfo,
                    buffer.as_mut_ptr().cast(),
                    size,
                )
            };
            if ok == 0 {
                let error = io::Error::last_os_error();
                let code = error.raw_os_error().map(|code| code as u32);
                return match code {
                    Some(ERROR_NO_MORE_FILES) => Ok(()),
                    // Only the first call tells us whether the file system knows this class.
                    Some(
                        ERROR_INVALID_PARAMETER | ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED,
                    ) if first => Err(io::Error::new(io::ErrorKind::Unsupported, error)),
                    _ => Err(error),
                };
            }
            first = false;
            parse_batch(&buffer, &mut each);
        }
    }

    /// Walks the chained records one call filled in.
    fn parse_batch(buffer: &[u64], each: &mut impl FnMut(DirEntryInfo)) {
        let base = buffer.as_ptr().cast::<u8>();
        let total = std::mem::size_of_val(buffer);
        let header = std::mem::offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
        let mut offset = 0usize;
        while offset + header <= total {
            // SAFETY: `offset` is inside the buffer and 8-byte aligned (the API aligns each
            // record); the header fits, checked above.
            let record = unsafe { &*base.add(offset).cast::<FILE_ID_EXTD_DIR_INFO>() };
            let name_units = record.FileNameLength as usize / 2;
            if offset + header + name_units * 2 > total {
                break;
            }
            // SAFETY: the name's bytes lie inside the buffer, checked above; u16 reads may be
            // unaligned only in theory, so read them unaligned.
            let name: Vec<u16> = (0..name_units)
                .map(|index| unsafe {
                    base.add(offset + header + index * 2)
                        .cast::<u16>()
                        .read_unaligned()
                })
                .collect();
            let is_dot = name == [u16::from(b'.')] || name == [u16::from(b'.'), u16::from(b'.')];
            if !is_dot {
                let id = record.FileId.Identifier;
                let low = u64::from_le_bytes(id[..8].try_into().unwrap_or_default());
                let high = u64::from_le_bytes(id[8..].try_into().unwrap_or_default());
                each(DirEntryInfo {
                    name: OsString::from_wide(&name),
                    attributes: record.FileAttributes,
                    reparse_tag: record.ReparsePointTag,
                    size: u64::try_from(record.EndOfFile).unwrap_or(0),
                    allocated: u64::try_from(record.AllocationSize).unwrap_or(0),
                    modified_unix_secs: filetime_to_unix(record.LastWriteTime),
                    // NTFS IDs fit in the low half; ReFS uses all 128 bits, folded here.
                    file_id: low ^ high.rotate_left(32),
                });
            }
            if record.NextEntryOffset == 0 {
                break;
            }
            offset += record.NextEntryOffset as usize;
        }
    }

    pub fn volume_serial(path: &Path) -> io::Result<u64> {
        let handle = open_dir(path)?;
        let mut serial = 0u32;
        // SAFETY: the handle is live; only the serial is asked for, the other outputs are null.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                handle.0,
                null_mut(),
                0,
                &mut serial,
                null_mut(),
                null_mut(),
                null_mut(),
                0,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(u64::from(serial))
    }
}

#[cfg(not(windows))]
mod imp {
    use std::{io, path::Path};

    use super::DirEntryInfo;

    pub fn read_dir(_dir: &Path, _each: impl FnMut(DirEntryInfo)) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "bulk listing is Windows only",
        ))
    }

    pub fn volume_serial(_path: &Path) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "volume serial is Windows only",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_prefixes_drive_and_unc_paths_once() {
        let text = |path: &str| String::from_utf16_lossy(&verbatim(Path::new(path)));
        assert_eq!(text("C:/Users/x"), "\\\\?\\C:\\Users\\x\0");
        assert_eq!(text(r"\\server\share\d"), "\\\\?\\UNC\\server\\share\\d\0");
        assert_eq!(text(r"\\?\C:\x"), "\\\\?\\C:\\x\0");
    }

    #[test]
    fn filetime_converts_to_unix_seconds() {
        assert_eq!(filetime_to_unix(116_444_736_000_000_000), Some(0));
        assert_eq!(filetime_to_unix(0), None);
    }

    #[cfg(windows)]
    #[test]
    fn lists_files_folders_and_shared_hard_link_ids() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("a.bin"), vec![1u8; 5000]).unwrap();
        std::fs::hard_link(dir.path().join("a.bin"), dir.path().join("b.bin")).unwrap();

        let mut seen = Vec::new();
        read_dir(dir.path(), |entry| seen.push(entry)).unwrap();
        seen.sort_by(|x, y| x.name.cmp(&y.name));
        let names: Vec<_> = seen
            .iter()
            .map(|e| e.name.to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.bin", "b.bin", "sub"]);
        assert!(seen[2].is_dir() && !seen[0].is_dir());
        assert_eq!(seen[0].size, 5000);
        assert!(seen[0].allocated >= 5000, "allocation covers the data");
        assert_eq!(seen[0].file_id, seen[1].file_id, "hard links share one ID");
        assert!(seen[0].modified_unix_secs.is_some());
        assert!(volume_serial(dir.path()).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn lists_a_folder_deeper_than_max_path() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = dir.path().to_path_buf();
        while deep.as_os_str().len() < 300 {
            deep.push("a_fairly_long_folder_name_for_depth");
        }
        let wide = verbatim(&deep);
        let long = std::path::PathBuf::from(String::from_utf16_lossy(&wide[..wide.len() - 1]));
        std::fs::create_dir_all(&long).unwrap();
        std::fs::write(long.join("f.txt"), b"x").unwrap();
        let mut count = 0;
        read_dir(&deep, |_| count += 1).unwrap();
        assert_eq!(count, 1);
    }

    #[cfg(windows)]
    #[test]
    fn missing_folder_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_dir(&dir.path().join("absent"), |_| {}).is_err());
    }
}
