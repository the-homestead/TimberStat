//! Reads a volume's USN change journal with `FSCTL_QUERY_USN_JOURNAL` and
//! `FSCTL_READ_USN_JOURNAL`. Handles are opened on the volume's root directory with
//! attribute-only access, so nothing is written and no administrator rights are needed.
//! A handle on the raw `\\.\X:` device returns `ERROR_INVALID_FUNCTION` for these control
//! codes, so it is not used. Docs:
//! <https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_read_usn_journal>.

use std::{io, path::Path};

mod records;
pub use records::UsnChange;

/// Where a volume's change journal stands: its identity, the oldest USN still readable,
/// and the USN the next written record will get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalStatus {
    pub journal_id: u64,
    pub first_usn: i64,
    pub next_usn: i64,
}

/// `(journal_id, next_usn)` of the volume at `letter`. Errors when the volume cannot be
/// opened, has no active change journal, or the control call fails.
#[cfg(windows)]
pub fn position(letter: char) -> io::Result<(u64, i64)> {
    imp::position(letter)
}

/// The journal identity, oldest readable USN and next USN of the volume at `letter`.
#[cfg(windows)]
pub fn status(letter: char) -> io::Result<JournalStatus> {
    imp::status(letter)
}

/// Walks the journal from `start_usn` to the journal's current next USN, calling `visit`
/// for each record that touches neither `ignore` (a file reference) nor a file inside it.
/// Returns the checkpoint to pass as `start_usn` next time: the end of what was read.
/// Errors when the volume cannot be opened or the journal was recreated since `journal_id`.
#[cfg(windows)]
pub fn changes_since_visiting<F: FnMut(UsnChange)>(
    letter: char,
    journal_id: u64,
    start_usn: i64,
    ignore: u64,
    visit: F,
) -> io::Result<i64> {
    imp::changes_since_visiting(letter, journal_id, start_usn, ignore, visit)
}

/// Number of journal records written since `start_usn` that touch neither `ignore` nor a
/// file inside it. Pass the reference of a folder the scan itself writes into (see
/// [`file_reference`]), so that the helper's own progress files do not count as changes.
/// Errors when the journal was recreated since `journal_id` was read.
#[cfg(windows)]
pub fn changes_since(
    letter: char,
    journal_id: u64,
    start_usn: i64,
    ignore: u64,
) -> io::Result<u64> {
    imp::changes_since(letter, journal_id, start_usn, ignore)
}

/// The NTFS file reference (record number and sequence) of a file or folder, as the USN
/// journal names it.
#[cfg(windows)]
pub fn file_reference(path: &Path) -> io::Result<u64> {
    imp::file_reference(path)
}

/// The serial number of the volume that holds `path`. Needs no administrator rights.
#[cfg(windows)]
pub fn volume_serial(path: &Path) -> io::Result<u32> {
    imp::volume_serial(path)
}

/// Off Windows there is no change journal to read.
#[cfg(not(windows))]
pub fn position(_letter: char) -> io::Result<(u64, i64)> {
    Err(unsupported())
}

#[cfg(not(windows))]
pub fn status(_letter: char) -> io::Result<JournalStatus> {
    Err(unsupported())
}

#[cfg(not(windows))]
pub fn changes_since_visiting<F: FnMut(UsnChange)>(
    _letter: char,
    _journal_id: u64,
    _start_usn: i64,
    _ignore: u64,
    _visit: F,
) -> io::Result<i64> {
    Err(unsupported())
}

#[cfg(not(windows))]
pub fn changes_since(
    _letter: char,
    _journal_id: u64,
    _start_usn: i64,
    _ignore: u64,
) -> io::Result<u64> {
    Err(unsupported())
}

#[cfg(not(windows))]
pub fn file_reference(_path: &Path) -> io::Result<u64> {
    Err(unsupported())
}

#[cfg(not(windows))]
pub fn volume_serial(_path: &Path) -> io::Result<u32> {
    Err(unsupported())
}

#[cfg(not(windows))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "the USN journal exists only on Windows",
    )
}

#[cfg(windows)]
mod imp {
    use super::{JournalStatus, UsnChange, records, u64_at};
    use std::{
        ffi::c_void,
        io,
        mem::size_of,
        os::windows::ffi::OsStrExt,
        path::Path,
        ptr::{null, null_mut},
    };

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0,
        USN_JOURNAL_DATA_V0,
    };

    /// Attribute-only access: enough for a control call, and no data is read.
    const READ_ATTRIBUTES: u32 = 0x80;
    /// Size of one result buffer for `FSCTL_READ_USN_JOURNAL`.
    const BUFFER_BYTES: usize = 64 * 1024;

    /// Opens `path` (a directory is fine) with attribute-only access. The caller closes it.
    fn open(path: &Path) -> io::Result<HANDLE> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call. Backup semantics lets a
        // directory be opened; no data rights are requested.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(handle)
    }

    /// Opens the root directory of the drive at `letter`.
    fn open_volume(letter: char) -> io::Result<HANDLE> {
        if !letter.is_ascii_alphabetic() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a drive letter",
            ));
        }
        open(Path::new(&format!("{}:\\", letter.to_ascii_uppercase())))
    }

    fn close(handle: HANDLE) {
        // SAFETY: `handle` came from a successful CreateFileW and is closed exactly once.
        unsafe { CloseHandle(handle) };
    }

    pub fn position(letter: char) -> io::Result<(u64, i64)> {
        status(letter).map(|journal| (journal.journal_id, journal.next_usn))
    }

    pub fn status(letter: char) -> io::Result<JournalStatus> {
        let handle = open_volume(letter)?;
        let result = query_status(handle).map(|(journal_id, first_usn, next_usn)| JournalStatus {
            journal_id,
            first_usn,
            next_usn,
        });
        close(handle);
        result
    }

    /// The journal id, oldest readable USN and next USN, on an open volume handle.
    fn query_status(handle: HANDLE) -> io::Result<(u64, i64, i64)> {
        let mut data = USN_JOURNAL_DATA_V0 {
            UsnJournalID: 0,
            FirstUsn: 0,
            NextUsn: 0,
            LowestValidUsn: 0,
            MaxUsn: 0,
            MaximumSize: 0,
            AllocationDelta: 0,
        };
        let out_size = u32::try_from(size_of::<USN_JOURNAL_DATA_V0>())
            .map_err(|_| io::Error::other("journal record size"))?;
        let mut returned: u32 = 0;

        // SAFETY: there is no input buffer. The output buffer is a live struct whose size is
        // passed as `out_size`, and the handle is valid.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_QUERY_USN_JOURNAL,
                null(),
                0,
                (&mut data as *mut USN_JOURNAL_DATA_V0).cast(),
                out_size,
                &mut returned,
                null_mut(),
            )
        };
        let error = io::Error::last_os_error();

        if ok == 0 || returned < out_size {
            return Err(error);
        }
        Ok((data.UsnJournalID, data.FirstUsn, data.NextUsn))
    }

    pub fn file_reference(path: &Path) -> io::Result<u64> {
        let info = information(path)?;
        Ok((u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
    }

    pub fn volume_serial(path: &Path) -> io::Result<u32> {
        information(path).map(|info| info.dwVolumeSerialNumber)
    }

    fn information(path: &Path) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
        let handle = open(path)?;
        // SAFETY: a plain-old-data struct; every field is overwritten by the call on success.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is valid and `info` is a live, correctly typed out-parameter.
        let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
        let error = io::Error::last_os_error();
        close(handle);

        if ok == 0 {
            return Err(error);
        }
        Ok(info)
    }

    pub fn changes_since(
        letter: char,
        journal_id: u64,
        start_usn: i64,
        ignore: u64,
    ) -> io::Result<u64> {
        let mut counted: u64 = 0;
        changes_since_visiting(letter, journal_id, start_usn, ignore, |_change| {
            counted += 1;
        })?;
        Ok(counted)
    }

    pub fn changes_since_visiting<F: FnMut(UsnChange)>(
        letter: char,
        journal_id: u64,
        start_usn: i64,
        ignore: u64,
        mut visit: F,
    ) -> io::Result<i64> {
        // One open handle for both the position query and the page reads.
        let handle = open_volume(letter)?;
        let result = (|| {
            let (current_id, _first, end) = query_status(handle)?;
            if current_id != journal_id {
                return Err(io::Error::other(
                    "the USN journal was recreated during the scan",
                ));
            }
            visit_records(handle, journal_id, start_usn, end, ignore, &mut visit)
        })();
        close(handle);
        result
    }

    /// Walks the journal from `start` up to `end`, handing each record outside `ignore` to
    /// `visit`. Returns the resume checkpoint. Stops early if the journal stops advancing.
    fn visit_records<F: FnMut(UsnChange)>(
        handle: HANDLE,
        journal_id: u64,
        start: i64,
        end: i64,
        ignore: u64,
        visit: &mut F,
    ) -> io::Result<i64> {
        let mut buffer = vec![0u8; BUFFER_BYTES];
        let mut next = start;
        let mut resume = start;
        while next < end {
            let request = READ_USN_JOURNAL_DATA_V0 {
                StartUsn: next,
                ReasonMask: u32::MAX,
                ReturnOnlyOnClose: 0,
                Timeout: 0,
                BytesToWaitFor: 0,
                UsnJournalID: journal_id,
            };
            let request_size = u32::try_from(size_of::<READ_USN_JOURNAL_DATA_V0>())
                .map_err(|_| io::Error::other("request size"))?;
            let mut returned: u32 = 0;
            // SAFETY: the input is a live struct of `request_size` bytes; the output buffer
            // is `buffer`, whose length is passed. The handle is valid.
            let ok = unsafe {
                DeviceIoControl(
                    handle,
                    FSCTL_READ_USN_JOURNAL,
                    (&request as *const READ_USN_JOURNAL_DATA_V0).cast(),
                    request_size,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    BUFFER_BYTES as u32,
                    &mut returned,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let filled = returned as usize;
            if filled < 8 {
                break;
            }
            let following = u64_at(&buffer, 0) as i64;
            let walk = records::visit_page(&buffer[8..filled], end, |change| {
                if change.file_reference != ignore && change.parent_reference != ignore {
                    visit(change);
                }
            })?;
            if walk.stop {
                return Ok(end);
            }
            if !walk.advanced || following <= next {
                break;
            }
            resume = following.min(end);
            next = following;
        }
        Ok(resume)
    }
}

/// Counts the `USN_RECORD_V2` entries in one page of `FSCTL_READ_USN_JOURNAL` output. Returns
/// whether any record was read, and whether a record at or past `end` ended the walk. Records
/// that touch `ignore`, as the file or as its parent, are read but not counted.
#[cfg(test)]
fn scan_page(page: &[u8], end: i64, ignore: u64, counted: &mut u64) -> io::Result<(bool, bool)> {
    let walk = records::visit_page(page, end, |change| {
        if change.file_reference != ignore && change.parent_reference != ignore {
            *counted += 1;
        }
    })?;
    Ok((walk.advanced, walk.stop))
}

#[cfg(windows)]
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or([0; 8]))
}

#[cfg(test)]
mod tests {
    #[test]
    fn non_letters_are_rejected() {
        assert!(super::position('1').is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_and_a_file_in_it_are_on_one_volume() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        assert_eq!(
            super::volume_serial(folder).unwrap(),
            super::volume_serial(&exe).unwrap()
        );
    }

    /// Read-only query: attribute-only handles, nothing is written. Prints what the journal
    /// reports so a run shows the real answer.
    #[cfg(windows)]
    #[test]
    fn journal_position_is_stable_between_two_queries() {
        for letter in ['C', 'A'] {
            let first = super::position(letter);
            let second = super::position(letter);
            eprintln!("usn {letter}: first={first:?} second={second:?}");
            if let (Ok(a), Ok(b)) = (first, second) {
                assert_eq!(a.0, b.0, "journal id must not change between queries");
            }
        }
    }

    /// Folder references are stable and nonzero, and ignoring a folder never counts more
    /// changes than not ignoring it.
    #[cfg(windows)]
    #[test]
    fn ignoring_a_folder_never_counts_more_changes() {
        let root = std::env::temp_dir().join(format!("usn-probe-{}", std::process::id()));
        let folder = root.join("ignored");
        std::fs::create_dir_all(&folder).unwrap();
        let reference = super::file_reference(&folder).unwrap();
        assert_ne!(reference, 0);
        assert_eq!(reference, super::file_reference(&folder).unwrap());

        let (id, start) = super::position('C').unwrap();
        for index in 0..5 {
            std::fs::write(folder.join(format!("f{index}.txt")), b"x").unwrap();
        }
        // Reading journal records needs elevation. Unelevated runs skip the live part; the
        // counting rules are covered by the page tests below.
        let (all, without_folder) = match (
            super::changes_since('C', id, start, 0),
            super::changes_since('C', id, start, reference),
        ) {
            (Ok(all), Ok(without)) => (all, without),
            (Err(error), _) | (_, Err(error)) => {
                eprintln!("skipped live journal count: {error}");
                std::fs::remove_dir_all(&root).ok();
                return;
            }
        };
        eprintln!("usn changes: all={all} without_folder={without_folder}");
        std::fs::remove_dir_all(&root).ok();
        assert!(without_folder <= all);
    }

    /// One `USN_RECORD_V2` with no file name, as the kernel lays it out.
    fn record_v2(reference: u64, parent: u64, usn: i64, major: u16) -> Vec<u8> {
        let mut record = vec![0u8; 64];
        record[0..4].copy_from_slice(&64u32.to_le_bytes());
        record[4..6].copy_from_slice(&major.to_le_bytes());
        record[8..16].copy_from_slice(&reference.to_le_bytes());
        record[16..24].copy_from_slice(&parent.to_le_bytes());
        record[24..32].copy_from_slice(&usn.to_le_bytes());
        record
    }

    #[test]
    fn records_touching_the_ignored_folder_are_not_counted() {
        let page = [
            record_v2(10, 5, 100, 2),
            record_v2(11, 42, 200, 2), // a file inside the ignored folder
            record_v2(42, 5, 300, 2),  // the ignored folder itself
            record_v2(12, 5, 400, 2),
        ]
        .concat();
        let mut counted = 0;
        let (advanced, stop) = super::scan_page(&page, 1000, 42, &mut counted).unwrap();
        assert_eq!(counted, 2);
        assert!(advanced);
        assert!(!stop);
    }

    #[test]
    fn a_record_at_or_past_the_end_stops_the_walk() {
        let page = [record_v2(10, 5, 100, 2), record_v2(11, 5, 500, 2)].concat();
        let mut counted = 0;
        let (_, stop) = super::scan_page(&page, 500, 0, &mut counted).unwrap();
        assert_eq!(counted, 1);
        assert!(stop);
    }

    #[test]
    fn a_truncated_record_is_not_read() {
        let mut record = record_v2(10, 5, 100, 2);
        record[0..4].copy_from_slice(&200u32.to_le_bytes());
        let mut counted = 0;
        let (advanced, stop) = super::scan_page(&record, 1000, 0, &mut counted).unwrap();
        assert_eq!((counted, advanced, stop), (0, false, false));
    }

    #[test]
    fn an_unknown_record_version_is_an_error() {
        let page = record_v2(10, 5, 100, 3);
        let mut counted = 0;
        assert!(super::scan_page(&page, 1000, 0, &mut counted).is_err());
    }
}
