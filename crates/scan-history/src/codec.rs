//! Compact binary encoding and checksum for persisted scans.
//!
//! File layout: `[magic(8)][schema_version u32][provenance_len u32][body_len u64][checksum(32)]`
//! followed by `[provenance: provenance_len][body: body_len]`.
//!
//! `checksum` is BLAKE3 over the concatenation of provenance and body bytes.
//! Integers are LEB128 varints, strings are a varint byte length plus UTF-8 bytes,
//! and timestamps use zigzag-encoded i64 varints with an explicit presence flag.

use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use blake3::Hasher;
use timberstat_filesystem::{EntryKind, ScanMethod, ScanProvenance};

use crate::error::Error;
use crate::record::{Scan, ScanEntry};
use crate::schema::CURRENT_SCHEMA;

pub const MAGIC: [u8; 8] = *b"TSTSCAN\0";
pub const HEADER_SIZE: usize = 8 + 4 + 4 + 8 + 32;
/// Bytes read at a time while checking a file for [`decode_summary`].
const SUMMARY_CHUNK: usize = 1 << 20;
const PARENT_NONE: u32 = u32::MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawScan {
    pub provenance: ScanProvenance,
    pub entries: Vec<ScanEntry>,
    pub schema_version: u32,
}

pub fn raw_from_scan(scan: &Scan) -> RawScan {
    RawScan {
        provenance: scan.provenance.clone(),
        entries: scan.entries.clone(),
        schema_version: scan.schema_version,
    }
}

fn put_uvarint(mut n: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if n == 0 {
            break;
        }
    }
}

fn get_uvarint(bytes: &[u8], pos: &mut usize) -> Result<u64, Error> {
    let mut result: u64 = 0;
    let mut shift = 0usize;
    for _ in 0..10 {
        if *pos >= bytes.len() {
            return Err(corrupt(bytes, "truncated varint"));
        }
        let byte = bytes[*pos];
        *pos += 1;
        result |= (u64::from(byte & 0x7f)) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
    }
    Err(corrupt(bytes, "varint too long"))
}

fn put_zigzag(n: i64, out: &mut Vec<u8>) {
    let encoded = ((n << 1) ^ (n >> 63)) as u64;
    put_uvarint(encoded, out);
}

fn zigzag_decode(encoded: u64) -> i64 {
    ((encoded >> 1) as i64) ^ -((encoded & 1) as i64)
}

fn corrupt(_bytes: &[u8], reason: &str) -> Error {
    Error::Corrupt {
        path: PathBuf::new(),
        reason: reason.to_string(),
    }
}

/// `len` bytes from `start`, or `None` when they do not all exist. Lengths come from the file,
/// so the end is computed without overflow.
fn take(bytes: &[u8], start: usize, len: usize) -> Option<&[u8]> {
    bytes.get(start..start.checked_add(len)?)
}

fn kind_code(kind: &EntryKind) -> u8 {
    match kind {
        EntryKind::File => 0,
        EntryKind::Directory => 1,
        EntryKind::Symlink => 2,
        EntryKind::Other => 3,
    }
}

fn encode_provenance(provenance: &ScanProvenance) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(provenance.method.code());
    put_zigzag(provenance.timestamp_unix_secs, &mut out);
    let encoded = provenance.root.as_os_str().as_encoded_bytes();
    put_uvarint(encoded.len() as u64, &mut out);
    out.extend_from_slice(encoded);
    out
}

fn decode_provenance(bytes: &[u8]) -> Result<ScanProvenance, Error> {
    let mut pos = 0usize;
    let method_code = get_uvarint(bytes, &mut pos)? as u8;
    let method =
        ScanMethod::from_code(method_code).ok_or_else(|| corrupt(bytes, "unknown scan method"))?;
    let timestamp = zigzag_decode(get_uvarint(bytes, &mut pos)?);
    let root_len = get_uvarint(bytes, &mut pos)? as usize;
    let root_bytes =
        take(bytes, pos, root_len).ok_or_else(|| corrupt(bytes, "truncated scan root"))?;
    let root = OsString::from(String::from_utf8_lossy(root_bytes).into_owned());
    Ok(ScanProvenance {
        method,
        timestamp_unix_secs: timestamp,
        root: root.into(),
    })
}

fn encode_entry(entry: &ScanEntry, version: u32) -> Vec<u8> {
    let mut out = Vec::new();
    put_uvarint(
        entry.parent.map(|p| p as u64).unwrap_or(PARENT_NONE as u64),
        &mut out,
    );
    let encoded = entry.name.as_encoded_bytes();
    put_uvarint(encoded.len() as u64, &mut out);
    out.extend_from_slice(encoded);
    out.push(kind_code(&entry.kind));
    put_uvarint(entry.logical_size, &mut out);
    if version >= 3 {
        put_optional_uvarint(entry.physical_size, &mut out);
    } else {
        put_uvarint(entry.physical_size.unwrap_or(0), &mut out);
    }
    // Presence flag first, then the value: the decoder reads them in this order.
    match entry.modified_unix_secs {
        Some(timestamp) => {
            put_uvarint(1, &mut out);
            put_zigzag(timestamp, &mut out);
        }
        None => put_uvarint(0, &mut out),
    }
    out.push(
        entry.readonly as u8
            | (entry.hardlink_duplicate as u8) << 1
            | (entry.unreadable as u8) << 2,
    );
    if version >= 2 {
        let has_identity = entry.identity.is_some();
        put_uvarint(if has_identity { 1 } else { 0 }, &mut out);
        if has_identity {
            let identity = entry.identity.unwrap();
            put_uvarint(identity.volume, &mut out);
            put_uvarint(identity.file_id, &mut out);
        }
    }
    if version >= 3 {
        put_optional_uvarint(entry.windows_attributes.map(u64::from), &mut out);
    }
    out
}

/// Presence flag (0 or 1), then the value when present.
fn put_optional_uvarint(value: Option<u64>, out: &mut Vec<u8>) {
    match value {
        Some(value) => {
            put_uvarint(1, out);
            put_uvarint(value, out);
        }
        None => put_uvarint(0, out),
    }
}

fn get_optional_uvarint(bytes: &[u8], pos: &mut usize) -> Result<Option<u64>, Error> {
    match get_uvarint(bytes, pos)? {
        0 => Ok(None),
        1 => Ok(Some(get_uvarint(bytes, pos)?)),
        _ => Err(corrupt(bytes, "invalid presence flag")),
    }
}

fn decode_entry(bytes: &[u8], pos: &mut usize, version: u32) -> Result<ScanEntry, Error> {
    let parent_raw = get_uvarint(bytes, pos)? as u32;
    let parent = if parent_raw == PARENT_NONE {
        None
    } else {
        Some(parent_raw)
    };
    let name_len = get_uvarint(bytes, pos)? as usize;
    let name_bytes =
        take(bytes, *pos, name_len).ok_or_else(|| corrupt(bytes, "truncated scan entry name"))?;
    *pos += name_len;
    let name = OsString::from(String::from_utf8_lossy(name_bytes).into_owned());
    let kind = match get_uvarint(bytes, pos)? {
        0 => EntryKind::File,
        1 => EntryKind::Directory,
        2 => EntryKind::Symlink,
        3 => EntryKind::Other,
        _ => return Err(corrupt(bytes, "unknown entry kind")),
    };
    let logical_size = get_uvarint(bytes, pos)?;
    let physical_size = if version >= 3 {
        get_optional_uvarint(bytes, pos)?
    } else {
        // Schemas 1 and 2 wrote 0 for an unknown physical size; keep that value.
        Some(get_uvarint(bytes, pos)?)
    };
    let modified_unix_secs = match get_uvarint(bytes, pos)? {
        0 => None,
        1 => Some(zigzag_decode(get_uvarint(bytes, pos)?)),
        _ => return Err(corrupt(bytes, "invalid presence flag")),
    };
    let flags = get_uvarint(bytes, pos)? as u8;
    let mut entry = ScanEntry {
        parent,
        name,
        kind,
        logical_size,
        physical_size,
        identity: None,
        hardlink_duplicate: (flags & 0x02) != 0,
        unreadable: (flags & 0x04) != 0,
        modified_unix_secs,
        readonly: (flags & 0x01) != 0,
        windows_attributes: None,
    };
    if version >= 2 {
        let has_identity = get_uvarint(bytes, pos)? == 1;
        if has_identity {
            let volume = get_uvarint(bytes, pos)?;
            let file_id = get_uvarint(bytes, pos)?;
            entry.identity = Some(timberstat_filesystem::FileIdentity { volume, file_id });
        }
    }
    if version >= 3 {
        entry.windows_attributes = get_optional_uvarint(bytes, pos)?
            .map(|bits| {
                u32::try_from(bits).map_err(|_| corrupt(bytes, "attribute bits out of range"))
            })
            .transpose()?;
    }
    Ok(entry)
}

pub fn encode(raw: &RawScan) -> Result<Vec<u8>, Error> {
    let provenance_bytes = encode_provenance(&raw.provenance);
    let mut body = Vec::new();
    for entry in &raw.entries {
        body.extend_from_slice(&encode_entry(entry, raw.schema_version));
    }
    let mut hasher = Hasher::new();
    hasher.update(&provenance_bytes);
    hasher.update(&body);
    let checksum = hasher.finalize().as_bytes().to_vec();
    let mut file_bytes = Vec::new();
    file_bytes.extend_from_slice(&MAGIC);
    file_bytes.extend_from_slice(&u32::to_le_bytes(raw.schema_version));
    file_bytes.extend_from_slice(&(provenance_bytes.len() as u32).to_le_bytes());
    file_bytes.extend_from_slice(&(body.len() as u64).to_le_bytes());
    file_bytes.extend_from_slice(&checksum);
    file_bytes.extend_from_slice(&provenance_bytes);
    file_bytes.extend_from_slice(&body);
    Ok(file_bytes)
}

/// The fixed-size start of a scan file.
struct Header {
    schema_version: u32,
    provenance_len: usize,
    body_len: usize,
    checksum: [u8; 32],
}

fn decode_header(bytes: &[u8; HEADER_SIZE], path: &Path) -> Result<Header, Error> {
    if bytes[..8] != MAGIC {
        return Err(corrupt_file(path, "invalid header"));
    }
    let too_long = |_| corrupt_file(path, "file truncated");
    let provenance_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    let body_len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    Ok(Header {
        schema_version: u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
        provenance_len: usize::try_from(provenance_len).map_err(too_long)?,
        body_len: usize::try_from(body_len).map_err(too_long)?,
        checksum: bytes[24..56].try_into().unwrap(),
    })
}

fn corrupt_file(path: &Path, reason: &str) -> Error {
    Error::Corrupt {
        path: path.to_path_buf(),
        reason: reason.to_string(),
    }
}

/// The provenance and schema version of a scan file. Checks the whole file against its
/// checksum, but does not decode the entries, which is most of the cost of loading one.
pub fn decode_summary(path: &Path) -> Result<(ScanProvenance, u32), Error> {
    let read_error = |source| Error::Io {
        operation: "read scan file",
        path: path.to_path_buf(),
        source,
    };
    let mut file = File::open(path).map_err(|source| Error::Io {
        operation: "open scan file",
        path: path.to_path_buf(),
        source,
    })?;
    let file_len = file.metadata().map_err(read_error)?.len();
    if file_len < HEADER_SIZE as u64 {
        return Err(corrupt_file(path, "invalid header"));
    }
    let mut header = [0u8; HEADER_SIZE];
    file.read_exact(&mut header).map_err(read_error)?;
    let header = decode_header(&header, path)?;
    let content_len = (header.provenance_len as u64).checked_add(header.body_len as u64);
    if content_len.is_none_or(|len| len > file_len - HEADER_SIZE as u64) {
        return Err(corrupt_file(path, "file truncated"));
    }

    let mut hasher = Hasher::new();
    let mut provenance = vec![0u8; header.provenance_len];
    file.read_exact(&mut provenance).map_err(read_error)?;
    hasher.update(&provenance);
    let mut left = header.body_len;
    let mut chunk = vec![0u8; left.min(SUMMARY_CHUNK)];
    while left > 0 {
        let part = &mut chunk[..left.min(SUMMARY_CHUNK)];
        file.read_exact(part).map_err(read_error)?;
        hasher.update(part);
        left -= part.len();
    }
    if hasher.finalize().as_bytes() != &header.checksum {
        return Err(corrupt_file(path, "checksum mismatch"));
    }
    Ok((decode_provenance(&provenance)?, header.schema_version))
}

pub fn decode_file(path: &Path) -> Result<RawScan, Error> {
    let mut file = File::open(path).map_err(|source| Error::Io {
        operation: "open scan file",
        path: path.to_path_buf(),
        source,
    })?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).map_err(|source| Error::Io {
        operation: "read scan file",
        path: path.to_path_buf(),
        source,
    })?;

    let Some(header) = buffer.first_chunk::<HEADER_SIZE>() else {
        return Err(corrupt_file(path, "invalid header"));
    };
    let header = decode_header(header, path)?;
    let content = &buffer[HEADER_SIZE..];
    let truncated = || corrupt_file(path, "file truncated");
    let provenance = take(content, 0, header.provenance_len).ok_or_else(truncated)?;
    let body = take(content, header.provenance_len, header.body_len).ok_or_else(truncated)?;

    let mut hasher = Hasher::new();
    hasher.update(provenance);
    hasher.update(body);
    if hasher.finalize().as_bytes() != &header.checksum {
        return Err(corrupt_file(path, "checksum mismatch"));
    }

    Ok(RawScan {
        provenance: decode_provenance(provenance)?,
        entries: decode_entries(header.schema_version, body)?,
        schema_version: header.schema_version,
    })
}

fn decode_entries(schema_version: u32, bytes: &[u8]) -> Result<Vec<ScanEntry>, Error> {
    let mut pos = 0usize;
    let mut entries = Vec::new();
    while pos < bytes.len() {
        entries.push(decode_entry(bytes, &mut pos, schema_version)?);
    }
    Ok(entries)
}

pub fn to_scan(raw: RawScan) -> Result<Scan, Error> {
    let mut scan = Scan::new(raw.provenance, raw.entries);
    if scan.schema_version != CURRENT_SCHEMA {
        crate::schema::migrate(scan.schema_version, &mut scan)?;
    }
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provenance_method_codes_match_the_persistent_format() {
        for (method, code) in [(ScanMethod::GenericTraversal, 1), (ScanMethod::NtfsMft, 2)] {
            let provenance = ScanProvenance {
                method,
                timestamp_unix_secs: 0,
                root: PathBuf::new(),
            };
            let encoded = encode_provenance(&provenance);
            assert_eq!(encoded.first(), Some(&code));
            assert_eq!(decode_provenance(&encoded).unwrap(), provenance);
        }
    }

    fn raw_with(kinds: &[EntryKind]) -> RawScan {
        RawScan {
            provenance: ScanProvenance {
                method: ScanMethod::GenericTraversal,
                timestamp_unix_secs: 7,
                root: PathBuf::from("root"),
            },
            entries: kinds
                .iter()
                .map(|kind| ScanEntry {
                    parent: None,
                    name: OsString::from("entry"),
                    kind: *kind,
                    logical_size: 1,
                    physical_size: None,
                    identity: None,
                    hardlink_duplicate: false,
                    unreadable: false,
                    modified_unix_secs: None,
                    readonly: false,
                    windows_attributes: None,
                })
                .collect(),
            schema_version: CURRENT_SCHEMA,
        }
    }

    #[test]
    fn every_entry_kind_loads_after_saving() {
        let raw = raw_with(&[
            EntryKind::File,
            EntryKind::Directory,
            EntryKind::Symlink,
            EntryKind::Other,
        ]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan");
        std::fs::write(&path, encode(&raw).unwrap()).unwrap();
        assert_eq!(decode_file(&path).unwrap(), raw);
        assert_eq!(
            decode_summary(&path).unwrap(),
            (raw.provenance, CURRENT_SCHEMA)
        );
    }

    #[test]
    fn damaged_files_are_errors_for_both_readers() {
        let good = encode(&raw_with(&[EntryKind::File])).unwrap();
        let mut flipped = good.clone();
        *flipped.last_mut().unwrap() ^= 1;
        let mut huge = good.clone();
        huge[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        let cut = good[..good.len() - 1].to_vec();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan");
        for bytes in [flipped, huge, cut, good[..20].to_vec(), Vec::new()] {
            std::fs::write(&path, &bytes).unwrap();
            assert!(matches!(decode_file(&path), Err(Error::Corrupt { .. })));
            assert!(matches!(decode_summary(&path), Err(Error::Corrupt { .. })));
        }
    }
}
