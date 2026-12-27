//! Compact binary encoding and checksum for persisted scans.
//!
//! File layout: `[magic(8)][schema_version u32][provenance_len u32][body_len u64][checksum(32)]`
//! followed by `[provenance: provenance_len][body: body_len]`.
//!
//! `checksum` is BLAKE3 over the concatenation of provenance and body bytes.
//! Integers are LEB128 varints, strings are a varint byte length plus UTF-8 bytes,
//! and timestamps use zigzag-encoded i64 varints with an explicit presence flag.

use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use blake3::Hasher;
use timberstat_filesystem::{
    EntryKind, FileIdentity, FileTree, Metadata, NewEntry, ScanMethod, ScanProvenance,
};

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
    pub journal: Option<crate::JournalCheckpoint>,
    pub schema_version: u32,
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

fn encode_provenance(
    provenance: &ScanProvenance,
    journal: Option<crate::JournalCheckpoint>,
    version: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(provenance.method.code());
    put_zigzag(provenance.timestamp_unix_secs, &mut out);
    let encoded = provenance.root.as_os_str().as_encoded_bytes();
    put_uvarint(encoded.len() as u64, &mut out);
    out.extend_from_slice(encoded);
    if version >= 4 {
        match journal {
            Some(checkpoint) => {
                out.push(1);
                put_uvarint(checkpoint.journal_id, &mut out);
                put_zigzag(checkpoint.next_usn, &mut out);
            }
            None => out.push(0),
        }
    }
    out
}

fn decode_provenance(
    bytes: &[u8],
    version: u32,
) -> Result<(ScanProvenance, Option<crate::JournalCheckpoint>), Error> {
    let mut pos = 0usize;
    let method_code = get_uvarint(bytes, &mut pos)? as u8;
    let method =
        ScanMethod::from_code(method_code).ok_or_else(|| corrupt(bytes, "unknown scan method"))?;
    let timestamp = zigzag_decode(get_uvarint(bytes, &mut pos)?);
    let root_len = get_uvarint(bytes, &mut pos)? as usize;
    let root_bytes =
        take(bytes, pos, root_len).ok_or_else(|| corrupt(bytes, "truncated scan root"))?;
    pos += root_len;
    let root = OsString::from(String::from_utf8_lossy(root_bytes).into_owned());
    let journal = if version >= 4 {
        match get_uvarint(bytes, &mut pos)? {
            0 => None,
            1 => {
                let journal_id = get_uvarint(bytes, &mut pos)?;
                let next_usn = zigzag_decode(get_uvarint(bytes, &mut pos)?);
                Some(crate::JournalCheckpoint {
                    journal_id,
                    next_usn,
                })
            }
            _ => return Err(corrupt(bytes, "unknown journal checkpoint flag")),
        }
    } else {
        None
    };
    Ok((
        ScanProvenance {
            method,
            timestamp_unix_secs: timestamp,
            root: root.into(),
        },
        journal,
    ))
}

/// Borrowed view of one entry's fields, so a scan file can be written straight from a
/// persisted [`ScanEntry`] or from a live tree node without building a second entry list.
struct EntryFields<'a> {
    parent: Option<u32>,
    name: &'a OsStr,
    kind: EntryKind,
    logical_size: u64,
    physical_size: Option<u64>,
    modified_unix_secs: Option<i64>,
    readonly: bool,
    hardlink_duplicate: bool,
    unreadable: bool,
    identity: Option<FileIdentity>,
    windows_attributes: Option<u32>,
}

impl EntryFields<'_> {
    fn from_scan(entry: &ScanEntry) -> EntryFields<'_> {
        EntryFields {
            parent: entry.parent,
            name: &entry.name,
            kind: entry.kind,
            logical_size: entry.logical_size,
            physical_size: entry.physical_size,
            modified_unix_secs: entry.modified_unix_secs,
            readonly: entry.readonly,
            hardlink_duplicate: entry.hardlink_duplicate,
            unreadable: entry.unreadable,
            identity: entry.identity,
            windows_attributes: entry.windows_attributes,
        }
    }
}

fn push_entry(out: &mut Vec<u8>, version: u32, entry: &EntryFields<'_>) {
    put_uvarint(
        entry.parent.map(u64::from).unwrap_or(PARENT_NONE as u64),
        out,
    );
    let encoded = entry.name.as_encoded_bytes();
    put_uvarint(encoded.len() as u64, out);
    out.extend_from_slice(encoded);
    out.push(kind_code(&entry.kind));
    put_uvarint(entry.logical_size, out);
    if version >= 3 {
        put_optional_uvarint(entry.physical_size, out);
    } else {
        put_uvarint(entry.physical_size.unwrap_or(0), out);
    }
    // Presence flag first, then the value: the decoder reads them in this order.
    match entry.modified_unix_secs {
        Some(timestamp) => {
            put_uvarint(1, out);
            put_zigzag(timestamp, out);
        }
        None => put_uvarint(0, out),
    }
    out.push(
        entry.readonly as u8
            | (entry.hardlink_duplicate as u8) << 1
            | (entry.unreadable as u8) << 2,
    );
    if version >= 2 {
        let has_identity = entry.identity.is_some();
        put_uvarint(if has_identity { 1 } else { 0 }, out);
        if let Some(identity) = entry.identity {
            put_uvarint(identity.volume, out);
            put_uvarint(identity.file_id, out);
        }
    }
    if version >= 3 {
        put_optional_uvarint(entry.windows_attributes.map(u64::from), out);
    }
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

/// Header, provenance and body in one allocation; the checksum covers provenance + body.
fn assemble(
    provenance: &ScanProvenance,
    journal: Option<crate::JournalCheckpoint>,
    schema_version: u32,
    body: Vec<u8>,
) -> Vec<u8> {
    let provenance_bytes = encode_provenance(provenance, journal, schema_version);
    let mut hasher = Hasher::new();
    hasher.update(&provenance_bytes);
    hasher.update(&body);
    let checksum = hasher.finalize();

    let mut out = Vec::with_capacity(HEADER_SIZE + provenance_bytes.len() + body.len());
    out.extend_from_slice(&[0u8; HEADER_SIZE]);
    out.extend_from_slice(&provenance_bytes);
    out.extend_from_slice(&body);
    out[..8].copy_from_slice(&MAGIC);
    out[8..12].copy_from_slice(&schema_version.to_le_bytes());
    out[12..16].copy_from_slice(&(provenance_bytes.len() as u32).to_le_bytes());
    out[16..24].copy_from_slice(&(body.len() as u64).to_le_bytes());
    out[24..56].copy_from_slice(checksum.as_bytes());
    out
}

#[cfg(test)]
pub fn encode(raw: &RawScan) -> Result<Vec<u8>, Error> {
    let mut body = Vec::with_capacity(raw.entries.len() * 48);
    for entry in &raw.entries {
        push_entry(
            &mut body,
            raw.schema_version,
            &EntryFields::from_scan(entry),
        );
    }
    Ok(assemble(
        &raw.provenance,
        raw.journal,
        raw.schema_version,
        body,
    ))
}

/// Encodes a persisted scan without cloning its entry list.
pub fn encode_scan(scan: &Scan) -> Result<Vec<u8>, Error> {
    let mut body = Vec::with_capacity(scan.entries.len() * 48);
    for entry in &scan.entries {
        push_entry(
            &mut body,
            scan.schema_version,
            &EntryFields::from_scan(entry),
        );
    }
    Ok(assemble(
        &scan.provenance,
        scan.journal,
        scan.schema_version,
        body,
    ))
}

/// Encodes a tree straight into the scan file format: no intermediate `ScanEntry` list.
pub fn encode_tree(
    provenance: &ScanProvenance,
    schema_version: u32,
    tree: &FileTree,
) -> Result<Vec<u8>, Error> {
    encode_tree_with_journal(provenance, None, schema_version, tree)
}

/// [`encode_tree`], also recording the USN journal checkpoint the scan started from.
pub fn encode_tree_with_journal(
    provenance: &ScanProvenance,
    journal: Option<crate::JournalCheckpoint>,
    schema_version: u32,
    tree: &FileTree,
) -> Result<Vec<u8>, Error> {
    let mut index_of = vec![PARENT_NONE; tree.len()];
    let mut body = Vec::with_capacity(tree.len() * 48);
    for (count, id) in tree.attached_ids().enumerate() {
        let node = tree
            .node(id)
            .ok_or_else(|| corrupt(&[], "scan history tree node is missing"))?;
        let index = u32::try_from(count)
            .map_err(|_| corrupt(&[], "scan history tree exceeds the index range"))?;
        let parent = node
            .parent()
            .map(|parent| index_of[parent.index()])
            .filter(|&value| value != PARENT_NONE);
        index_of[id.index()] = index;
        let metadata = node.metadata();
        push_entry(
            &mut body,
            schema_version,
            &EntryFields {
                parent,
                name: tree.name(id).unwrap_or(std::ffi::OsStr::new("")),
                kind: node.kind(),
                logical_size: node.logical_size(),
                physical_size: node.physical_size(),
                modified_unix_secs: metadata.modified_unix_secs,
                readonly: metadata.readonly,
                hardlink_duplicate: node.is_hardlink_duplicate(),
                unreadable: node.is_unreadable(),
                identity: node.identity(),
                windows_attributes: metadata.windows_attributes,
            },
        );
    }
    Ok(assemble(provenance, journal, schema_version, body))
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
    Ok((
        decode_provenance(&provenance, header.schema_version)?.0,
        header.schema_version,
    ))
}

fn read_scan_file(path: &Path) -> Result<Vec<u8>, Error> {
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
    Ok(buffer)
}

pub fn decode_file(path: &Path) -> Result<RawScan, Error> {
    let buffer = read_scan_file(path)?;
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

    let (provenance, journal) = decode_provenance(provenance, header.schema_version)?;
    Ok(RawScan {
        provenance,
        entries: decode_entries(header.schema_version, body)?,
        journal,
        schema_version: header.schema_version,
    })
}

/// Decodes a current-schema scan file straight into a tree: no intermediate `ScanEntry`
/// list is kept, and each decoded name moves into its node.
///
/// An older schema returns [`Error::UnsupportedVersion`] so the caller can load and
/// migrate it through [`to_scan`].
pub fn decode_file_to_tree(path: &Path) -> Result<(FileTree, ScanProvenance), Error> {
    let buffer = read_scan_file(path)?;
    let Some(header) = buffer.first_chunk::<HEADER_SIZE>() else {
        return Err(corrupt_file(path, "invalid header"));
    };
    let header = decode_header(header, path)?;
    let content = &buffer[HEADER_SIZE..];
    let truncated = || corrupt_file(path, "file truncated");
    let provenance_bytes = take(content, 0, header.provenance_len).ok_or_else(truncated)?;
    let body = take(content, header.provenance_len, header.body_len).ok_or_else(truncated)?;

    let mut hasher = Hasher::new();
    hasher.update(provenance_bytes);
    hasher.update(body);
    if hasher.finalize().as_bytes() != &header.checksum {
        return Err(corrupt_file(path, "checksum mismatch"));
    }
    if header.schema_version != CURRENT_SCHEMA {
        return Err(Error::UnsupportedVersion {
            path: path.to_path_buf(),
            found: header.schema_version,
            supported: CURRENT_SCHEMA,
        });
    }

    let provenance = decode_provenance(provenance_bytes, header.schema_version)?.0;
    let mut pos = 0usize;
    let mut ids: Vec<timberstat_filesystem::NodeId> = Vec::new();
    let mut tree: Option<FileTree> = None;
    let mut index = 0usize;
    while pos < body.len() {
        let ScanEntry {
            parent,
            name,
            kind,
            logical_size,
            physical_size,
            identity,
            hardlink_duplicate,
            unreadable,
            modified_unix_secs,
            readonly,
            windows_attributes,
        } = decode_entry(body, &mut pos, header.schema_version)?;
        let new_entry = NewEntry {
            name,
            kind,
            logical_size,
            physical_size,
            identity,
            hardlink_duplicate,
            unreadable,
            metadata: Metadata {
                modified_unix_secs,
                readonly,
                unix_mode: None,
                windows_attributes,
            },
        };
        if let Some(built) = tree.as_mut() {
            let parent_index = parent
                .map(|parent| parent as usize)
                .filter(|&parent| parent < index)
                .ok_or_else(|| {
                    corrupt_file(path, &format!("scan entry {index} has no valid parent"))
                })?;
            let parent_id = ids[parent_index];
            let id = built
                .add_child(parent_id, new_entry)
                .map_err(|error| corrupt_file(path, &format!("scan entry {index}: {error}")))?;
            ids.push(id);
        } else {
            if parent.is_some() {
                return Err(corrupt_file(path, "scan root entry has a parent"));
            }
            let built = FileTree::with_root(new_entry);
            ids.push(built.root());
            tree = Some(built);
        }
        index += 1;
    }
    let Some(mut tree) = tree else {
        return Err(corrupt_file(path, "scan has no root entry"));
    };
    tree.roll_up();
    Ok((tree, provenance))
}

fn decode_entries(schema_version: u32, bytes: &[u8]) -> Result<Vec<ScanEntry>, Error> {
    let mut pos = 0usize;
    let mut entries = Vec::new();
    while pos < bytes.len() {
        entries.push(decode_entry(bytes, &mut pos, schema_version)?);
    }
    Ok(entries)
}

/// Loads a saved scan file straight into a tree, its provenance and its journal checkpoint.
pub fn load_tree_with_journal(
    path: &std::path::Path,
) -> Result<(FileTree, ScanProvenance, Option<crate::JournalCheckpoint>), Error> {
    let raw = decode_file(path)?;
    let journal = raw.journal;
    let scan = to_scan(raw)?;
    let provenance = scan.provenance.clone();
    let tree = scan.to_tree().map_err(|error| Error::Invalid {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    Ok((tree, provenance, journal))
}

pub fn to_scan(raw: RawScan) -> Result<Scan, Error> {
    let mut scan = Scan::new(raw.provenance, raw.entries);
    if scan.schema_version != CURRENT_SCHEMA {
        crate::schema::migrate(scan.schema_version, &mut scan)?;
    }
    scan.set_journal(raw.journal);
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
            let encoded = encode_provenance(&provenance, None, CURRENT_SCHEMA);
            assert_eq!(encoded.first(), Some(&code));
            assert_eq!(
                decode_provenance(&encoded, CURRENT_SCHEMA).unwrap().0,
                provenance
            );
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
            journal: None,
            schema_version: CURRENT_SCHEMA,
        }
    }

    #[test]
    fn save_tree_file_stores_a_tree_with_a_journal_checkpoint() {
        use timberstat_filesystem::{Metadata, NewEntry};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("baseline.tscan");
        let provenance = ScanProvenance {
            method: ScanMethod::NtfsMft,
            timestamp_unix_secs: 7,
            root: PathBuf::from("C:/"),
        };
        let tree = FileTree::with_root(NewEntry::directory(
            OsString::from("C:"),
            Metadata::default(),
        ));
        let checkpoint = crate::JournalCheckpoint {
            journal_id: 42,
            next_usn: 900,
        };
        crate::save_tree_file(&path, &provenance, Some(checkpoint), &tree).unwrap();
        let (loaded, loaded_provenance, loaded_checkpoint) =
            crate::load_tree_with_journal(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded_provenance, provenance);
        assert_eq!(loaded_checkpoint, Some(checkpoint));
    }

    #[test]
    fn journal_checkpoint_survives_a_round_trip() {
        let mut raw = raw_with(&[EntryKind::File]);
        let checkpoint = crate::JournalCheckpoint {
            journal_id: 0x1122_3344_5566_7788,
            next_usn: 123_456_789,
        };
        raw.journal = Some(checkpoint);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan");
        std::fs::write(&path, encode(&raw).unwrap()).unwrap();
        let decoded = decode_file(&path).unwrap();
        assert_eq!(decoded.journal, Some(checkpoint));
        let scan = to_scan(decoded).unwrap();
        assert_eq!(scan.journal, Some(checkpoint));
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
    fn tree_reader_loads_current_schema_and_defers_older_ones() {
        let provenance = ScanProvenance {
            method: ScanMethod::GenericTraversal,
            timestamp_unix_secs: 9,
            root: PathBuf::from("root"),
        };
        let entry = |name: &str, kind: EntryKind| NewEntry {
            name: OsString::from(name),
            kind,
            logical_size: 5,
            physical_size: Some(8),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
        };
        let mut tree = FileTree::with_root(entry("root", EntryKind::Directory));
        tree.add_child(tree.root(), entry("child.txt", EntryKind::File))
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan");
        let bytes = encode_tree(&provenance, CURRENT_SCHEMA, &tree).unwrap();
        std::fs::write(&path, bytes).unwrap();

        let (loaded, loaded_provenance) = decode_file_to_tree(&path).unwrap();
        assert_eq!(loaded_provenance, provenance);
        assert_eq!(loaded.len(), 2);
        let root = loaded.root();
        let child = loaded.children(root).next().unwrap();
        assert_eq!(loaded.name(child).unwrap(), OsStr::new("child.txt"));

        let mut old = raw_with(&[EntryKind::Directory]);
        old.schema_version = CURRENT_SCHEMA - 1;
        std::fs::write(&path, encode(&old).unwrap()).unwrap();
        assert!(matches!(
            decode_file_to_tree(&path),
            Err(Error::UnsupportedVersion { .. })
        ));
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
