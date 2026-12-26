//! Bulk directory listing on Windows: one handle per folder, entries read in 64 KiB batches with
//! `NtQueryDirectoryFile(FileIdExtdDirectoryInformation)`. Each entry carries its size, on-disk
//! allocation, modified time, attributes, reparse tag and 128-bit file ID, so the walk never opens
//! a file. Paths are passed with the `\\?\` prefix, so folders deeper than `MAX_PATH` list too.
//!
//! Child folders can be opened relative to their parent's handle ([`open_child`], via
//! `NtOpenFile` and the parent as `RootDirectory`). Resolving a full path re-walks every component
//! on every open, which on a drive with a million folders is measurable CPU time; a relative open
//! resolves one name. The scanner keeps the parent handle alive while it uses it.
//!
//! Docs:
//! <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex>
//! <https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntcreatedirectoryobject>
//! and <https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntquerydirectoryfile>.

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

/// Bytes per listing call. Room for several hundred entries, so a folder is one or two calls.
const BATCH_BYTES: usize = 64 * 1024;

/// Reusable scratch buffer for [`read_dir_with`] and [`read_dir_handle`].
///
/// One per listing thread: a walk over many folders then allocates and zeroes the
/// 64 KiB buffer once per worker instead of once per folder.
pub struct ReadBuffer {
    // u64 storage keeps the buffer 8-byte aligned, which the directory record requires.
    #[cfg_attr(not(windows), allow(dead_code))]
    words: Vec<u64>,
}

impl ReadBuffer {
    pub fn new() -> Self {
        Self {
            words: vec![0u64; BATCH_BYTES / 8],
        }
    }
}

impl Default for ReadBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Lists `dir`, calling `each` for every entry except `.` and `..`.
///
/// Returns [`io::ErrorKind::Unsupported`] when the file system cannot answer this listing (for
/// example FAT and exFAT); the caller then lists the folder another way.
pub fn read_dir(dir: &Path, each: impl FnMut(DirEntryInfo)) -> io::Result<()> {
    let mut buffer = ReadBuffer::new();
    read_dir_with(dir, &mut buffer, each)
}

/// Same as [`read_dir`], reusing `buffer` across calls on one thread.
pub fn read_dir_with(
    dir: &Path,
    buffer: &mut ReadBuffer,
    each: impl FnMut(DirEntryInfo),
) -> io::Result<()> {
    imp::read_dir(dir, &mut buffer.words, each)
}

/// An open folder handle (Windows). Keeping it open lets child folders be opened relative to it
/// with [`open_child`]. Thread-safe: several threads may open children through the same handle.
#[cfg(windows)]
pub use imp::DirHandle;

/// Opens `dir` by full path. Used once per walk for the scan root (Windows).
#[cfg(windows)]
pub fn open_root(dir: &Path) -> io::Result<DirHandle> {
    imp::open_root(dir)
}

/// Opens the folder `name` inside `parent` without resolving a full path (Windows).
#[cfg(windows)]
pub fn open_child(parent: &DirHandle, name: &std::ffi::OsStr) -> io::Result<DirHandle> {
    imp::open_child(parent, name)
}

/// Lists an open folder handle, reusing `buffer` across calls (Windows).
///
/// Returns [`io::ErrorKind::Unsupported`] when the file system cannot answer the bulk listing.
#[cfg(windows)]
pub fn read_dir_handle(
    handle: &DirHandle,
    buffer: &mut ReadBuffer,
    each: impl FnMut(DirEntryInfo),
) -> io::Result<()> {
    imp::read_dir_handle(handle, &mut buffer.words, each)
}

/// The serial number of the volume holding `path`, which with a file ID names a file uniquely.
pub fn volume_serial(path: &Path) -> io::Result<u64> {
    imp::volume_serial(path)
}

/// `path` with the `\\?\` prefix, so Windows does not cut it at `MAX_PATH`. Forward slashes are
/// turned into backslashes, because the prefix turns off that conversion.
///
/// Built straight from the wide units, so no UTF-8 round trip and one allocation.
#[cfg(windows)]
fn verbatim(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;

    const BACKSLASH: u16 = b'\\' as u16;
    let units: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                BACKSLASH
            } else {
                unit
            }
        })
        .collect();
    let verbatim = units.starts_with(&[BACKSLASH, BACKSLASH, b'?' as u16, BACKSLASH]);
    let unc = !verbatim && units.starts_with(&[BACKSLASH, BACKSLASH]);
    let mut wide = Vec::with_capacity(units.len() + 8);
    // `\\?\UNC\` replaces the leading `\\`, so the share name follows the prefix directly.
    let skip = if verbatim {
        0
    } else if unc {
        wide.extend(r"\\?\UNC\".encode_utf16());
        2
    } else {
        wide.extend(r"\\?\".encode_utf16());
        0
    };
    wide.extend_from_slice(&units[skip..]);
    wide.push(0);
    wide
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
        ffi::{OsStr, OsString},
        io,
        mem::{size_of, zeroed},
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::Path,
        ptr::{null, null_mut},
    };

    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_DIRECTORY_FILE, FILE_ID_EXTD_DIR_INFORMATION, FILE_OPEN_FOR_BACKUP_INTENT,
        FILE_SYNCHRONOUS_IO_NONALERT, FileIdExtdDirectoryInformation, NtOpenFile,
        NtQueryDirectoryFile,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, HANDLE, INVALID_HANDLE_VALUE, OBJ_CASE_INSENSITIVE, RtlNtStatusToDosError,
        STATUS_BUFFER_OVERFLOW, STATUS_NO_MORE_FILES, UNICODE_STRING,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, GetVolumeInformationByHandleW, OPEN_EXISTING,
        SYNCHRONIZE,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    use super::{DirEntryInfo, filetime_to_unix, verbatim};

    const STATUS_SUCCESS: i32 = 0;
    const STATUS_INVALID_INFO_CLASS: i32 = 0xC000_0003_u32 as i32;
    const STATUS_INVALID_PARAMETER: i32 = 0xC000_000D_u32 as i32;
    const STATUS_NOT_SUPPORTED: i32 = 0xC000_00BB_u32 as i32;

    /// Closes the handle when dropped.
    pub struct DirHandle {
        handle: HANDLE,
        /// True on NTFS, where a query that leaves room for another maximum-size entry
        /// has already returned every entry, so the extra `NO_MORE_FILES` call is skipped.
        ntfs: bool,
    }

    // SAFETY: a directory handle is a process-wide kernel object; lookups relative to it
    // (NtCreateFile with it as RootDirectory) and directory queries on it are safe to use from
    // any thread. A walk only ever queries a handle from the thread that opened it.
    unsafe impl Send for DirHandle {}
    unsafe impl Sync for DirHandle {}

    impl Drop for DirHandle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful open and is closed once, here.
            unsafe { CloseHandle(self.handle) };
        }
    }

    /// True when the volume behind `handle` reports NTFS.
    fn volume_is_ntfs(handle: HANDLE) -> bool {
        const NTFS: [u16; 4] = [b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16];
        let mut name = [0u16; 16];
        // SAFETY: the handle is live and `name` is a writable buffer of 16 UTF-16 units.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                handle,
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                name.as_mut_ptr(),
                name.len() as u32,
            )
        };
        if ok == 0 {
            return false;
        }
        let len = name
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(name.len());
        name[..len] == NTFS
    }

    fn nt_error(status: i32) -> io::Error {
        // SAFETY: plain ntdll call that maps an NTSTATUS to a Win32 error code.
        let code = unsafe { RtlNtStatusToDosError(status) };
        io::Error::from_raw_os_error(code as i32)
    }

    /// Opens a folder by full path. Used once per walk, for the root.
    pub fn open_root(dir: &Path) -> io::Result<DirHandle> {
        let wide = verbatim(dir);
        // SAFETY: `wide` is NUL-terminated and outlives the call. Backup semantics are what lets
        // CreateFileW open a folder; listing access plus SYNCHRONIZE is what the Nt query needs.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY | SYNCHRONIZE,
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
        Ok(DirHandle {
            handle,
            ntfs: volume_is_ntfs(handle),
        })
    }

    /// Opens `name` inside `parent` with one name lookup instead of a full-path resolve.
    pub fn open_child(parent: &DirHandle, name: &OsStr) -> io::Result<DirHandle> {
        let wide: Vec<u16> = name.encode_wide().collect();
        let Some(byte_len) = u16::try_from(wide.len() * 2)
            .ok()
            .filter(|_| !wide.is_empty())
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "folder name is empty or too long",
            ));
        };
        let unicode = UNICODE_STRING {
            Length: byte_len,
            MaximumLength: byte_len,
            Buffer: wide.as_ptr() as *mut u16,
        };
        // SAFETY: plain-old-data struct, then every pointer points at locals alive for the call.
        let mut attributes: OBJECT_ATTRIBUTES = unsafe { zeroed() };
        attributes.Length = size_of::<OBJECT_ATTRIBUTES>() as u32;
        attributes.RootDirectory = parent.handle;
        attributes.ObjectName = &unicode;
        attributes.Attributes = OBJ_CASE_INSENSITIVE;
        let mut handle: HANDLE = null_mut();
        // SAFETY: all pointers are valid for the duration of the call.
        let mut iosb: IO_STATUS_BLOCK = unsafe { zeroed() };
        // SAFETY: `wide` and `unicode` outlive the call; `handle` and `iosb` are writable locals.
        let status = unsafe {
            NtOpenFile(
                &mut handle,
                FILE_LIST_DIRECTORY | SYNCHRONIZE,
                &attributes,
                &mut iosb,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                FILE_DIRECTORY_FILE | FILE_OPEN_FOR_BACKUP_INTENT | FILE_SYNCHRONOUS_IO_NONALERT,
            )
        };
        if status < 0 {
            return Err(nt_error(status));
        }
        Ok(DirHandle {
            handle,
            ntfs: parent.ntfs,
        })
    }

    /// Lists `dir` through a fresh handle; kept for callers that only have a path.
    pub fn read_dir(
        dir: &Path,
        buffer: &mut Vec<u64>,
        each: impl FnMut(DirEntryInfo),
    ) -> io::Result<()> {
        let handle = open_root(dir)?;
        read_dir_handle(&handle, buffer, each)
    }

    /// Lists an open folder handle with `NtQueryDirectoryFile`.
    pub fn read_dir_handle(
        handle: &DirHandle,
        buffer: &mut Vec<u64>,
        mut each: impl FnMut(DirEntryInfo),
    ) -> io::Result<()> {
        let bytes = size_of_val(buffer.as_slice());
        let size = u32::try_from(bytes).map_err(io::Error::other)?;
        let mut iosb: IO_STATUS_BLOCK = unsafe { zeroed() };
        let mut first = true;
        loop {
            // SAFETY: the handle is live, `buffer` is a live aligned region of `size` bytes,
            // and `iosb` is a live local.
            let status = unsafe {
                NtQueryDirectoryFile(
                    handle.handle,
                    null_mut(),
                    None,
                    null(),
                    &mut iosb,
                    buffer.as_mut_ptr().cast(),
                    size,
                    FileIdExtdDirectoryInformation,
                    false,
                    null(),
                    first,
                )
            };
            if status == STATUS_NO_MORE_FILES {
                return Ok(());
            }
            if status == STATUS_SUCCESS || status == STATUS_BUFFER_OVERFLOW {
                let returned = iosb.Information.min(bytes);
                if returned == 0 {
                    return Ok(());
                }
                parse_batch(buffer, returned, &mut each);
                // NTFS packs entries until the next one does not fit. If room for a
                // maximum-size entry is left over on a SUCCESS call, every entry was
                // already returned, so skip the call that only reports NO_MORE_FILES.
                const MAX_ENTRY_BYTES: usize =
                    std::mem::offset_of!(FILE_ID_EXTD_DIR_INFORMATION, FileName) + 255 * 2;
                if handle.ntfs && status == STATUS_SUCCESS && returned + MAX_ENTRY_BYTES <= bytes {
                    return Ok(());
                }
                first = false;
                continue;
            }
            if first
                && matches!(
                    status,
                    STATUS_INVALID_INFO_CLASS | STATUS_INVALID_PARAMETER | STATUS_NOT_SUPPORTED
                )
            {
                // Only the first call tells us whether the file system knows this class.
                let error = nt_error(status);
                return Err(io::Error::new(io::ErrorKind::Unsupported, error));
            }
            return Err(nt_error(status));
        }
    }

    /// UTF-16 units a name can occupy before the stack copy spills to the heap.
    const INLINE_NAME_UNITS: usize = 64;

    /// Walks the chained records one call filled in, up to `valid_bytes`.
    fn parse_batch(buffer: &[u64], valid_bytes: usize, each: &mut impl FnMut(DirEntryInfo)) {
        let base = buffer.as_ptr().cast::<u8>();
        let total = valid_bytes.min(size_of_val(buffer));
        let header = std::mem::offset_of!(FILE_ID_EXTD_DIR_INFORMATION, FileName);
        let mut offset = 0usize;
        while offset + header <= total {
            // SAFETY: `offset` is inside the buffer and 8-byte aligned (the API aligns each
            // record); the header fits, checked above.
            let record = unsafe { &*base.add(offset).cast::<FILE_ID_EXTD_DIR_INFORMATION>() };
            let name_units = record.FileNameLength as usize / 2;
            if offset + header + name_units * 2 > total {
                break;
            }
            // SAFETY: the name's bytes lie inside the buffer, checked above; u16 reads may be
            // unaligned only in theory, so read them unaligned.
            let unit = |index: usize| unsafe {
                base.add(offset + header + index * 2)
                    .cast::<u16>()
                    .read_unaligned()
            };
            let dot = u16::from(b'.');
            let is_dot = (name_units == 1 && unit(0) == dot)
                || (name_units == 2 && unit(0) == dot && unit(1) == dot);
            if !is_dot {
                // Build the OsString in one allocation: short names (nearly all of them)
                // copy through the stack, longer ones through a heap buffer.
                let name = if name_units <= INLINE_NAME_UNITS {
                    let mut inline = [0u16; INLINE_NAME_UNITS];
                    for (index, slot) in inline.iter_mut().enumerate().take(name_units) {
                        *slot = unit(index);
                    }
                    OsString::from_wide(&inline[..name_units])
                } else {
                    let wide: Vec<u16> = (0..name_units).map(unit).collect();
                    OsString::from_wide(&wide)
                };
                let id = record.FileId.Identifier;
                let low = u64::from_le_bytes(id[..8].try_into().unwrap_or_default());
                let high = u64::from_le_bytes(id[8..].try_into().unwrap_or_default());
                each(DirEntryInfo {
                    name,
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
        let handle = open_root(path)?;
        let mut serial = 0u32;
        // SAFETY: the handle is live; only the serial is asked for, the other outputs are null.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                handle.handle,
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

    pub fn read_dir(
        _dir: &Path,
        _buffer: &mut Vec<u64>,
        _each: impl FnMut(DirEntryInfo),
    ) -> io::Result<()> {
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

    #[cfg(windows)]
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
    fn a_child_handle_lists_the_same_entries_as_a_full_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/x.bin"), b"x").unwrap();

        let root = open_root(dir.path()).unwrap();
        let child = open_child(&root, std::ffi::OsStr::new("sub")).unwrap();
        let mut buffer = ReadBuffer::new();
        let mut seen = Vec::new();
        read_dir_handle(&child, &mut buffer, |entry| seen.push(entry.name)).unwrap();
        assert_eq!(seen, ["x.bin"]);

        assert!(open_child(&root, std::ffi::OsStr::new("absent")).is_err());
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
    fn lists_a_folder_larger_than_one_buffer_batch() {
        let dir = tempfile::tempdir().unwrap();
        let padded = "x".repeat(90);
        let count = 900;
        for index in 0..count {
            let name = format!("file_{index:04}_{padded}");
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let mut names = Vec::new();
        read_dir(dir.path(), |entry| {
            names.push(entry.name.to_string_lossy().into_owned());
        })
        .unwrap();
        names.sort();
        assert_eq!(names.len(), count);
        assert!(names[0].starts_with("file_0000_"));
        assert!(names[count - 1].starts_with(&format!("file_{:04}_", count - 1)));
    }

    #[cfg(windows)]
    #[test]
    fn missing_folder_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_dir(&dir.path().join("absent"), |_| {}).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn read_dir_with_reuses_one_buffer_across_listings() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.bin"), b"x").unwrap();
        let mut buffer = ReadBuffer::new();
        let mut first = Vec::new();
        read_dir_with(dir.path(), &mut buffer, |entry| first.push(entry.name)).unwrap();
        let mut second = Vec::new();
        read_dir_with(dir.path(), &mut buffer, |entry| second.push(entry.name)).unwrap();
        assert_eq!(first, ["a.bin"]);
        assert_eq!(first, second);
    }
}
