//! Parses `USN_RECORD_V2` entries out of an `FSCTL_READ_USN_JOURNAL` page.
//! Layout: <https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v2>.

use std::ffi::OsString;
#[cfg(any(windows, test))]
use std::io;

/// Size of the fixed part of a `USN_RECORD_V2`, up to and including the file name offset.
#[cfg(any(windows, test))]
pub(crate) const RECORD_V2_MIN: usize = 60;

/// Seconds between the FILETIME epoch (1601-01-01) and the Unix epoch.
#[cfg(any(windows, test))]
const FILETIME_UNIX_EPOCH_SECS: i64 = 11_644_473_600;
#[cfg(any(windows, test))]
const FILETIME_TICKS_PER_SEC: i64 = 10_000_000;

/// One `USN_RECORD_V2` entry from a volume's change journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsnChange {
    /// Update sequence number; grows along the journal and orders the changes.
    pub usn: i64,
    /// File reference: record number in the low 48 bits, sequence number in the high 16.
    pub file_reference: u64,
    /// File reference of the folder holding the file when the change was logged.
    pub parent_reference: u64,
    /// Win32 `USN_REASON_*` flags: what happened to the file.
    pub reason: u32,
    /// Win32 `FILE_ATTRIBUTE_*` flags at the time of the change.
    pub attributes: u32,
    /// Last-write time in Unix seconds, or `None` when the record carries no timestamp.
    pub modified_unix_secs: Option<i64>,
    /// The file name relative to its parent folder.
    pub name: OsString,
}

/// Outcome of walking one page: whether any record was read, and whether a record at or
/// past the requested end stopped the walk.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageWalk {
    pub advanced: bool,
    pub stop: bool,
}

/// Calls `visit` for each complete `USN_RECORD_V2` in `page` whose USN is below `end`.
/// A truncated record ends the walk quietly; an unknown major version is an error.
#[cfg(any(windows, test))]
pub(crate) fn visit_page(
    page: &[u8],
    end: i64,
    mut visit: impl FnMut(UsnChange),
) -> io::Result<PageWalk> {
    let mut pos = 0usize;
    let mut advanced = false;
    while pos + RECORD_V2_MIN <= page.len() {
        let length = u32::from_le_bytes(page[pos..pos + 4].try_into().unwrap_or([0; 4]));
        let length = length as usize;
        if length < RECORD_V2_MIN || pos + length > page.len() {
            break;
        }
        let major = u16::from_le_bytes(page[pos + 4..pos + 6].try_into().unwrap_or([0; 2]));
        if major != 2 {
            return Err(io::Error::other("unsupported USN record version"));
        }
        let usn = u64_at(page, pos + 24) as i64;
        if usn >= end {
            return Ok(PageWalk {
                advanced,
                stop: true,
            });
        }
        advanced = true;
        visit(parse_record(&page[pos..pos + length], usn)?);
        pos += length;
    }
    Ok(PageWalk {
        advanced,
        stop: false,
    })
}

#[cfg(any(windows, test))]
fn parse_record(record: &[u8], usn: i64) -> io::Result<UsnChange> {
    let file_reference = u64_at(record, 8);
    let parent_reference = u64_at(record, 16);
    let timestamp = u64_at(record, 32) as i64;
    let reason = u32::from_le_bytes(record[40..44].try_into().unwrap_or([0; 4]));
    let attributes = u32::from_le_bytes(record[52..56].try_into().unwrap_or([0; 4]));
    let name_length = usize::from(u16::from_le_bytes(
        record[56..58].try_into().unwrap_or([0; 2]),
    ));
    let name_offset = usize::from(u16::from_le_bytes(
        record[58..60].try_into().unwrap_or([0; 2]),
    ));
    let name_end = name_offset
        .checked_add(name_length)
        .filter(|end| *end <= record.len() && name_length % 2 == 0)
        .ok_or_else(|| io::Error::other("USN record name is out of bounds"))?;
    let name_bytes = &record[name_offset..name_end];
    let mut units = Vec::with_capacity(name_bytes.len() / 2);
    for index in 0..name_bytes.len() / 2 {
        let at = index * 2;
        units.push(u16::from_le_bytes([name_bytes[at], name_bytes[at + 1]]));
    }
    Ok(UsnChange {
        usn,
        file_reference,
        parent_reference,
        reason,
        attributes,
        modified_unix_secs: (timestamp > 0)
            .then(|| timestamp / FILETIME_TICKS_PER_SEC - FILETIME_UNIX_EPOCH_SECS),
        name: wide_to_os_string(&units),
    })
}

#[cfg(any(windows, test))]
fn wide_to_os_string(units: &[u16]) -> OsString {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(units)
    }
    #[cfg(not(windows))]
    {
        OsString::from(String::from_utf16_lossy(units))
    }
}

#[cfg(any(windows, test))]
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or([0; 8]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(reference: u64, parent: u64, usn: i64, name: &str, timestamp: u64) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let name_bytes = units.len() * 2;
        let length = RECORD_V2_MIN + name_bytes;
        let mut bytes = vec![0u8; length];
        bytes[0..4].copy_from_slice(&(length as u32).to_le_bytes());
        bytes[4..6].copy_from_slice(&2u16.to_le_bytes());
        bytes[8..16].copy_from_slice(&reference.to_le_bytes());
        bytes[16..24].copy_from_slice(&parent.to_le_bytes());
        bytes[24..32].copy_from_slice(&usn.to_le_bytes());
        bytes[32..40].copy_from_slice(&timestamp.to_le_bytes());
        bytes[40..44].copy_from_slice(&0x100u32.to_le_bytes()); // FILE_CREATE
        bytes[52..56].copy_from_slice(&0x20u32.to_le_bytes()); // ARCHIVE
        bytes[56..58].copy_from_slice(&(name_bytes as u16).to_le_bytes());
        bytes[58..60].copy_from_slice(&(RECORD_V2_MIN as u16).to_le_bytes());
        for (index, unit) in units.iter().enumerate() {
            let at = RECORD_V2_MIN + index * 2;
            bytes[at..at + 2].copy_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn a_page_yields_every_named_record_below_end() {
        let page = [
            record(10, 5, 100, "alpha.txt", 133_000_000_000_000_000),
            record(11, 5, 200, "beta", 0),
        ]
        .concat();
        let mut seen = Vec::new();
        let walk = visit_page(&page, 1_000, |change| seen.push(change)).unwrap();
        assert_eq!(
            walk,
            PageWalk {
                advanced: true,
                stop: false
            }
        );
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].usn, 100);
        assert_eq!(seen[0].file_reference, 10);
        assert_eq!(seen[0].parent_reference, 5);
        assert_eq!(seen[0].reason, 0x100);
        assert_eq!(seen[0].attributes, 0x20);
        assert_eq!(seen[0].name, OsString::from("alpha.txt"));
        assert!(seen[0].modified_unix_secs.is_some());
        assert_eq!(seen[1].name, OsString::from("beta"));
        assert_eq!(seen[1].modified_unix_secs, None);
    }

    #[test]
    fn a_record_at_the_end_is_not_visited() {
        let page = [record(10, 5, 100, "a", 0), record(11, 5, 200, "b", 0)].concat();
        let mut seen = Vec::new();
        let walk = visit_page(&page, 200, |change| seen.push(change)).unwrap();
        assert_eq!(
            walk,
            PageWalk {
                advanced: true,
                stop: true
            }
        );
        assert_eq!(seen.len(), 1);
    }

    #[test]
    fn a_truncated_record_stops_the_walk() {
        let mut bytes = record(10, 5, 100, "a", 0);
        let length = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        bytes[0..4].copy_from_slice(&(length + 10).to_le_bytes());
        let mut seen = Vec::new();
        let walk = visit_page(&bytes, 1_000, |change| seen.push(change)).unwrap();
        assert_eq!(
            walk,
            PageWalk {
                advanced: false,
                stop: false
            }
        );
        assert!(seen.is_empty());
    }

    #[test]
    fn a_bad_name_range_is_an_error() {
        let mut bytes = record(10, 5, 100, "a", 0);
        bytes[58..60].copy_from_slice(&100u16.to_le_bytes());
        assert!(visit_page(&bytes, 1_000, |_| {}).is_err());
    }

    #[test]
    fn an_unknown_version_is_an_error() {
        let mut bytes = record(10, 5, 100, "a", 0);
        bytes[4..6].copy_from_slice(&3u16.to_le_bytes());
        assert!(visit_page(&bytes, 1_000, |_| {}).is_err());
    }

    #[test]
    fn timestamps_convert_to_unix_seconds() {
        let unix = 1_700_000_000i64;
        let filetime = (unix + FILETIME_UNIX_EPOCH_SECS) as u64 * 10_000_000;
        let bytes = record(10, 5, 100, "a", filetime);
        let mut seen = Vec::new();
        visit_page(&bytes, 1_000, |change| seen.push(change)).unwrap();
        assert_eq!(seen[0].modified_unix_secs, Some(unix));
    }
}
