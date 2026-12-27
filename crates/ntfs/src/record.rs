//! One MFT file record: fixups, header flags, and the attributes this reader needs
//! ($FILE_NAME, unnamed $DATA, $ATTRIBUTE_LIST presence).

use crate::{
    NtfsError, bytes,
    runlist::{self, Run},
};

const ATTR_STANDARD_INFORMATION: u32 = 0x10;
const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_END: u32 = 0xFFFF_FFFF;
const FLAG_IN_USE: u16 = 0x01;
const FLAG_DIRECTORY: u16 = 0x02;

/// A name from `$FILE_NAME`, with the directory record it lives in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameEntry {
    pub parent: u64,
    /// 0 POSIX, 1 Win32, 2 DOS (8.3), 3 Win32 and DOS in one name.
    pub namespace: u8,
    pub name: String,
}

/// Size of the unnamed `$DATA` stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataInfo {
    pub logical: u64,
    pub allocated: u64,
}

/// One entry of `$ATTRIBUTE_LIST`: the record that holds one piece of an attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListEntry {
    pub attr_type: u32,
    /// Virtual cluster where this piece starts. Only the piece at 0 carries the sizes.
    pub lowest_vcn: u64,
    /// Record number holding this piece.
    pub segment: u64,
    /// Named attributes (alternate streams) are never read by this reader.
    pub named: bool,
}

/// Where a record's `$ATTRIBUTE_LIST` is stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AttributeList {
    /// No list: every attribute of the file is in this record.
    #[default]
    Absent,
    /// The list lives in the record and was parsed.
    Resident(Vec<ListEntry>),
    /// The list lives in clusters. Its entries cannot be read from this record alone.
    NonResident,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    pub in_use: bool,
    pub is_dir: bool,
    /// Record sequence number from the MFT header; with the record number it forms the
    /// file reference the USN journal reports.
    pub sequence: u16,
    /// Base record number for extension records; 0 for base records.
    pub base: u64,
    pub names: Vec<NameEntry>,
    /// Last modification time from `$STANDARD_INFORMATION`, seconds since the Unix epoch.
    pub modified_unix_secs: Option<i64>,
    /// Raw `FILE_ATTRIBUTE_*` bits from `$STANDARD_INFORMATION`.
    pub windows_attributes: Option<u32>,
    pub data: Option<DataInfo>,
    /// Runs of the unnamed `$DATA` when non-resident. Needed to find the MFT itself.
    pub data_runs: Option<Vec<Run>>,
    /// Starting VCN of the unnamed `$DATA` piece in this record. Zero when it is whole here.
    pub data_lowest_vcn: u64,
    pub has_attribute_list: bool,
    pub attribute_list: AttributeList,
}

/// Parses one record in place; fixups are undone inside `buf`.
/// Returns `Ok(None)` for slots that do not hold a `FILE` record.
pub fn parse_record(buf: &mut [u8], bytes_per_sector: usize) -> Result<Option<Record>, NtfsError> {
    if bytes::slice(buf, 0, 4, "record signature")? != b"FILE" {
        return Ok(None);
    }
    // Unused slots are most of a mostly-empty MFT; skip their fixups and attributes.
    if bytes::u16_at(buf, 0x16, "record flags")? & FLAG_IN_USE == 0 {
        return Ok(Some(Record::default()));
    }
    apply_fixups(buf, bytes_per_sector)?;

    let flags = bytes::u16_at(buf, 0x16, "record flags")?;
    let mut record = Record {
        in_use: flags & FLAG_IN_USE != 0,
        is_dir: flags & FLAG_DIRECTORY != 0,
        sequence: bytes::u16_at(buf, 0x10, "sequence number")?,
        base: bytes::record_number(bytes::u64_at(buf, 0x20, "base record")?),
        ..Record::default()
    };

    let mut pos = usize::from(bytes::u16_at(buf, 0x14, "first attribute")?);
    loop {
        let attr_type = bytes::u32_at(buf, pos, "attribute type")?;
        if attr_type == ATTR_END {
            break;
        }
        let length = bytes::u32_at(buf, pos + 4, "attribute length")? as usize;
        if length < 16 || pos + length > buf.len() {
            return Err(NtfsError::Corrupt("attribute length"));
        }
        let attr = &buf[pos..pos + length];
        let non_resident = bytes::u8_at(attr, 8, "residency")? != 0;
        let name_len = bytes::u8_at(attr, 9, "attribute name length")?;

        match attr_type {
            ATTR_STANDARD_INFORMATION if !non_resident => {
                let (modified, attributes) = parse_standard_information(attr)?;
                record.modified_unix_secs = modified;
                record.windows_attributes = attributes;
            }
            ATTR_ATTRIBUTE_LIST => {
                record.has_attribute_list = true;
                record.attribute_list = if non_resident {
                    AttributeList::NonResident
                } else {
                    AttributeList::Resident(parse_attribute_list(attr)?)
                };
            }
            ATTR_FILE_NAME if !non_resident => {
                if let Some(name) = parse_file_name(attr)? {
                    record.names.push(name);
                }
            }
            ATTR_DATA if name_len == 0 && record.data.is_none() => {
                let (data, runs) = parse_data(attr, non_resident)?;
                record.data = Some(data);
                record.data_runs = runs;
                record.data_lowest_vcn = if non_resident {
                    bytes::u64_at(attr, 16, "data lowest vcn")?
                } else {
                    0
                };
            }
            _ => {}
        }
        pos += length;
    }
    Ok(Some(record))
}

/// Undoes the per-sector fixups. The last two bytes of every sector were overwritten
/// with the update sequence number; the originals are kept in the update array.
fn apply_fixups(buf: &mut [u8], bytes_per_sector: usize) -> Result<(), NtfsError> {
    let usa_offset = usize::from(bytes::u16_at(buf, 4, "update sequence offset")?);
    let usa_count = usize::from(bytes::u16_at(buf, 6, "update sequence count")?);
    if usa_count < 2 || bytes_per_sector < 2 {
        return Err(NtfsError::Corrupt("update sequence"));
    }
    let usn = bytes::slice(buf, usa_offset, 2, "update sequence number")?.to_vec();

    for index in 1..usa_count {
        let sector_end = index * bytes_per_sector - 2;
        let original = bytes::slice(buf, usa_offset + 2 * index, 2, "fixup entry")?.to_vec();
        if bytes::slice(buf, sector_end, 2, "sector tail")? != usn.as_slice() {
            return Err(NtfsError::FixupMismatch);
        }
        buf[sector_end..sector_end + 2].copy_from_slice(&original);
    }
    Ok(())
}

/// Parses a resident `$ATTRIBUTE_LIST`. Each entry is at least 26 bytes; the entry length
/// field says where the next one starts.
fn parse_attribute_list(attr: &[u8]) -> Result<Vec<ListEntry>, NtfsError> {
    const FIXED_PART: usize = 26;
    let value_len = bytes::u32_at(attr, 16, "attribute list length")? as usize;
    let value_offset = usize::from(bytes::u16_at(attr, 20, "attribute list offset")?);
    let value = bytes::slice(attr, value_offset, value_len, "attribute list value")?;

    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos < value.len() {
        let entry_len = usize::from(bytes::u16_at(value, pos + 4, "list entry length")?);
        if entry_len < FIXED_PART || pos + entry_len > value.len() {
            return Err(NtfsError::Corrupt("attribute list entry length"));
        }
        entries.push(ListEntry {
            attr_type: bytes::u32_at(value, pos, "list attribute type")?,
            lowest_vcn: bytes::u64_at(value, pos + 8, "list lowest vcn")?,
            segment: bytes::record_number(bytes::u64_at(value, pos + 16, "list segment")?),
            named: bytes::u8_at(value, pos + 6, "list name length")? != 0,
        });
        pos += entry_len;
    }
    Ok(entries)
}

fn parse_standard_information(attr: &[u8]) -> Result<(Option<i64>, Option<u32>), NtfsError> {
    let modified = filetime_to_unix(bytes::u64_at(attr, 16, "standard information modified")?);
    let attributes = bytes::u32_at(attr, 56, "standard information attributes")?;
    Ok((modified, Some(attributes)))
}

/// Converts a Windows FILETIME (100 ns ticks since 1601) to Unix seconds.
fn filetime_to_unix(filetime: u64) -> Option<i64> {
    (filetime != 0).then(|| (filetime / 10_000_000) as i64 - 11_644_473_600)
}

fn parse_file_name(attr: &[u8]) -> Result<Option<NameEntry>, NtfsError> {
    let value_len = bytes::u32_at(attr, 16, "name value length")? as usize;
    let value_offset = usize::from(bytes::u16_at(attr, 20, "name value offset")?);
    let value = bytes::slice(attr, value_offset, value_len, "name value")?;

    let parent = bytes::record_number(bytes::u64_at(value, 0, "name parent")?);
    let name_len = usize::from(bytes::u8_at(value, 0x40, "name length")?);
    let namespace = bytes::u8_at(value, 0x41, "name namespace")?;
    let raw = bytes::slice(value, 0x42, name_len * 2, "name characters")?;
    // Decode straight into the String: no intermediate Vec<u16> per name.
    let units = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair));
    // A fixed small hint: the on-disk length is at most 255 UTF-16 units, and a constant
    // capacity keeps the allocation from tracking untrusted metadata.
    const NAME_CAPACITY_HINT: usize = 24;
    let mut name = String::with_capacity(NAME_CAPACITY_HINT);
    for unit in char::decode_utf16(units) {
        name.push(unit.unwrap_or(char::REPLACEMENT_CHARACTER));
    }
    Ok(Some(NameEntry {
        parent,
        namespace,
        name,
    }))
}

fn parse_data(attr: &[u8], non_resident: bool) -> Result<(DataInfo, Option<Vec<Run>>), NtfsError> {
    if !non_resident {
        let value_len = bytes::u32_at(attr, 16, "resident data length")?;
        return Ok((
            DataInfo {
                logical: u64::from(value_len),
                allocated: 0,
            },
            None,
        ));
    }
    let allocated = bytes::u64_at(attr, 40, "allocated size")?;
    let logical = bytes::u64_at(attr, 48, "real size")?;
    let runlist_offset = usize::from(bytes::u16_at(attr, 32, "runlist offset")?);
    // The offset comes from disk and may point past the attribute.
    let runlist = attr
        .get(runlist_offset..)
        .ok_or(NtfsError::Truncated("runlist"))?;
    let runs = runlist::decode(runlist)?;
    Ok((DataInfo { logical, allocated }, Some(runs)))
}

#[cfg(test)]
mod tests {
    use super::{filetime_to_unix, parse_data};

    #[test]
    fn a_runlist_offset_past_the_attribute_is_an_error() {
        let mut attr = [0u8; 64];
        attr[32] = 200;
        assert!(parse_data(&attr, true).is_err());
    }

    #[test]
    fn filetime_converts_a_known_date_and_treats_zero_as_unknown() {
        // 2000-02-29 00:00:00 UTC.
        assert_eq!(filetime_to_unix(125_962_560_000_000_000), Some(951_782_400));
        assert_eq!(filetime_to_unix(0), None);
    }
}
