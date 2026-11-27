//! Builds a volume whose `$MFT` is fragmented. Record 0 holds the first run and an
//! `$ATTRIBUTE_LIST` that names extension record 3, which holds the second run. The
//! reader must follow that list to see records past the first run, and must fail
//! loudly when the list cannot be followed.

use std::io::{Cursor, Read};

use timberstat_filesystem::{FileTree, NodeId};
use timberstat_ntfs::{
    Catalog, ChangeCheck, ChangeJournal, JournalPosition, NtfsError, ReadStats, parse_boot_sector,
    read_records, summarize_volume_checked,
};

const CLUSTER: usize = 4096;
const RECORD: usize = 1024;
const MFT_LCN: usize = 4;
/// Second MFT run: records 8..16 start here.
const SECOND_LCN: usize = 20;
const ATTR_LIST: u32 = 0x20;
const ATTR_DATA: u32 = 0x80;

fn attr_resident(attr_type: u32, value: &[u8]) -> Vec<u8> {
    let length = (24 + value.len() + 7) & !7;
    let mut attr = vec![0u8; length];
    attr[0..4].copy_from_slice(&attr_type.to_le_bytes());
    attr[4..8].copy_from_slice(&(length as u32).to_le_bytes());
    attr[16..20].copy_from_slice(&(value.len() as u32).to_le_bytes());
    attr[20..22].copy_from_slice(&24u16.to_le_bytes());
    attr[24..24 + value.len()].copy_from_slice(value);
    attr
}

/// A non-resident unnamed `$DATA` piece that starts at `lowest_vcn`.
fn attr_data_piece(lowest_vcn: u64, logical: u64, allocated: u64, runs: &[u8]) -> Vec<u8> {
    let length = (64 + runs.len() + 7) & !7;
    let mut attr = vec![0u8; length];
    attr[0..4].copy_from_slice(&ATTR_DATA.to_le_bytes());
    attr[4..8].copy_from_slice(&(length as u32).to_le_bytes());
    attr[8] = 1;
    attr[16..24].copy_from_slice(&lowest_vcn.to_le_bytes());
    attr[32..34].copy_from_slice(&64u16.to_le_bytes());
    attr[40..48].copy_from_slice(&allocated.to_le_bytes());
    attr[48..56].copy_from_slice(&logical.to_le_bytes());
    attr[56..64].copy_from_slice(&logical.to_le_bytes());
    attr[64..64 + runs.len()].copy_from_slice(runs);
    attr
}

/// One unnamed `$DATA` entry of an `$ATTRIBUTE_LIST`: 26 fixed bytes, padded to 32.
fn list_entry(lowest_vcn: u64, segment: u64) -> Vec<u8> {
    let mut entry = vec![0u8; 32];
    entry[0..4].copy_from_slice(&ATTR_DATA.to_le_bytes());
    entry[4..6].copy_from_slice(&32u16.to_le_bytes());
    entry[7] = 26;
    entry[8..16].copy_from_slice(&lowest_vcn.to_le_bytes());
    entry[16..24].copy_from_slice(&segment.to_le_bytes());
    entry
}

fn list_attr(entries: &[Vec<u8>]) -> Vec<u8> {
    attr_resident(ATTR_LIST, &entries.concat())
}

fn file_name_value(parent: u64, namespace: u8, name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut value = vec![0u8; 0x42 + units.len() * 2];
    value[0..8].copy_from_slice(&parent.to_le_bytes());
    value[0x40] = units.len() as u8;
    value[0x41] = namespace;
    for (index, unit) in units.iter().enumerate() {
        value[0x42 + index * 2..0x44 + index * 2].copy_from_slice(&unit.to_le_bytes());
    }
    value
}

fn attr_name(parent: u64, namespace: u8, name: &str) -> Vec<u8> {
    attr_resident(0x30, &file_name_value(parent, namespace, name))
}

/// One 1 KiB record with the update sequence applied, as the disk stores it.
fn record(flags: u16, base: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = vec![0u8; RECORD];
    buf[0..4].copy_from_slice(b"FILE");
    buf[4..6].copy_from_slice(&0x30u16.to_le_bytes());
    buf[6..8].copy_from_slice(&3u16.to_le_bytes());
    buf[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes());
    buf[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
    buf[0x20..0x28].copy_from_slice(&base.to_le_bytes());

    let mut pos = 0x38;
    for attr in attrs {
        buf[pos..pos + attr.len()].copy_from_slice(attr);
        pos += attr.len();
    }
    buf[pos..pos + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

    let usn = [0x01u8, 0x00];
    buf[0x30..0x32].copy_from_slice(&usn);
    for (index, sector_end) in [510usize, 1022].iter().enumerate() {
        let original = [buf[*sector_end], buf[*sector_end + 1]];
        buf[0x32 + index * 2..0x34 + index * 2].copy_from_slice(&original);
        buf[*sector_end..*sector_end + 2].copy_from_slice(&usn);
    }
    buf
}

fn empty_slot() -> Vec<u8> {
    vec![0u8; RECORD]
}

fn boot_sector() -> Vec<u8> {
    let mut sector = vec![0u8; 512];
    sector[3..11].copy_from_slice(b"NTFS    ");
    sector[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
    sector[0x0D] = 8;
    sector[0x30..0x38].copy_from_slice(&(MFT_LCN as u64).to_le_bytes());
    sector[0x40] = (-10i8) as u8;
    sector
}

/// Volume with a 16-record MFT: records 0..8 at `MFT_LCN`, records 8..16 at `SECOND_LCN`.
/// Record 0 carries `list` as its `$ATTRIBUTE_LIST`.
fn volume(list: Vec<u8>) -> Vec<u8> {
    let rec0 = record(
        0x01,
        0,
        &[
            attr_name(5, 1, "$MFT"),
            // Two clusters of the MFT, then the rest lives in extension record 3.
            attr_data_piece(
                0,
                16 * RECORD as u64,
                16 * RECORD as u64,
                &[0x11, 0x02, 0x04, 0x00],
            ),
            list,
        ],
    );
    // Extension record 3: VCN 2 onwards, two clusters at `SECOND_LCN`.
    let extension = record(
        0x01,
        0,
        &[attr_data_piece(2, 0, 0, &[0x11, 0x02, 0x14, 0x00])],
    );
    let first_half = [
        rec0,
        empty_slot(),
        empty_slot(),
        extension,
        empty_slot(),
        record(0x03, 0, &[attr_name(5, 3, ".")]),
        empty_slot(),
        empty_slot(),
    ];
    let mut second_half = vec![empty_slot(); 8];
    // Record 8 is past the first run: a file only the followed list can reach.
    second_half[0] = record(
        0x01,
        0,
        &[attr_name(5, 1, "late.txt"), attr_resident(0x80, b"late")],
    );

    let mut image = vec![0u8; (SECOND_LCN + 2) * CLUSTER];
    image[..512].copy_from_slice(&boot_sector());
    let first_at = MFT_LCN * CLUSTER;
    image[first_at..first_at + 8 * RECORD].copy_from_slice(&first_half.concat());
    let second_at = SECOND_LCN * CLUSTER;
    image[second_at..second_at + 8 * RECORD].copy_from_slice(&second_half.concat());
    image
}

fn read_volume(image: Vec<u8>) -> Result<(FileTree, ReadStats), NtfsError> {
    let mut cursor = Cursor::new(image);
    let mut sector = [0u8; 512];
    cursor.read_exact(&mut sector).unwrap();
    let boot = parse_boot_sector(&sector)?;

    let mut catalog = Catalog::new();
    let stats = read_records(&mut cursor, boot, |number, record| {
        catalog.insert(number, record);
    })?;
    let (tree, _) = catalog.into_tree("C:")?;
    Ok((tree, stats))
}

fn child_named(tree: &FileTree, parent: NodeId, name: &str) -> Option<NodeId> {
    tree.children(parent).find(|id| {
        tree.node(*id)
            .is_some_and(|node| node.name() == std::ffi::OsStr::new(name))
    })
}

#[test]
fn fragmented_mft_is_read_through_its_attribute_list() {
    let list = list_attr(&[list_entry(0, 0), list_entry(2, 3)]);
    let (tree, stats) = read_volume(volume(list)).unwrap();

    assert_eq!(stats.slots, 16, "records past the first MFT run were read");
    assert_eq!(stats.bad_records, 0);
    let late = child_named(&tree, NodeId::ROOT, "late.txt").expect("record 8 is in the second run");
    assert_eq!(tree.node(late).unwrap().logical_size(), 4);

    let mft = child_named(&tree, NodeId::ROOT, "$MFT").expect("$MFT is a real file");
    assert_eq!(tree.node(mft).unwrap().logical_size(), 16 * RECORD as u64);

    let totals = tree.node(NodeId::ROOT).unwrap().totals();
    assert!(totals.complete, "every listed piece was found");
    assert_eq!(totals.logical, 4 + 16 * RECORD as u64);
}

#[test]
fn list_piece_outside_the_mapped_mft_fails_the_read() {
    // Record 12 lies in the second run, which only record 3 maps. Nothing maps it here.
    let list = list_attr(&[list_entry(0, 0), list_entry(2, 12)]);
    let error = read_volume(volume(list)).unwrap_err();
    assert!(matches!(error, NtfsError::Unsupported(_)), "got {error:?}");
}

#[test]
fn non_resident_mft_attribute_list_fails_the_read() {
    // Only the flag matters here: a non-resident list cannot be read from record 0.
    let mut list = vec![0u8; 72];
    list[0..4].copy_from_slice(&ATTR_LIST.to_le_bytes());
    list[4..8].copy_from_slice(&72u32.to_le_bytes());
    list[8] = 1;
    let error = read_volume(volume(list)).unwrap_err();
    assert!(matches!(error, NtfsError::Unsupported(_)), "got {error:?}");
}

/// Hands out a scripted start position and change count.
struct ScriptedJournal {
    position: Option<std::io::Result<JournalPosition>>,
    changes: Option<std::io::Result<u64>>,
}

impl ChangeJournal for ScriptedJournal {
    fn position(&mut self) -> std::io::Result<JournalPosition> {
        self.position
            .take()
            .unwrap_or_else(|| Err(std::io::Error::other("script ended")))
    }

    fn count_changes(&mut self, _from: JournalPosition) -> std::io::Result<u64> {
        self.changes
            .take()
            .unwrap_or_else(|| Err(std::io::Error::other("script ended")))
    }
}

fn at(next_usn: i64) -> std::io::Result<JournalPosition> {
    Ok(JournalPosition {
        journal_id: 1,
        next_usn,
    })
}

/// Runs the checked summary on the synthetic volume, written to a scratch file. Each call
/// gets its own file, because the tests run in parallel.
fn checked_summary(
    position: std::io::Result<JournalPosition>,
    changes: std::io::Result<u64>,
) -> (bool, ChangeCheck) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let unique = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "timberstat-ntfs-{}-{unique}.img",
        std::process::id()
    ));
    std::fs::write(
        &path,
        volume(list_attr(&[list_entry(0, 0), list_entry(2, 3)])),
    )
    .unwrap();
    let mut journal = ScriptedJournal {
        position: Some(position),
        changes: Some(changes),
    };
    let result = summarize_volume_checked(path.to_str().unwrap(), &mut journal, |_| {});
    std::fs::remove_file(&path).ok();
    let (summary, _tree, check) = result.unwrap();
    (summary.complete, check)
}

#[test]
fn unchanged_journal_keeps_the_summary_complete() {
    let (complete, check) = checked_summary(at(100), Ok(0));
    assert_eq!(check, ChangeCheck::Unchanged);
    assert!(complete);
}

#[test]
fn recorded_changes_mark_the_summary_incomplete() {
    let (complete, check) = checked_summary(at(100), Ok(3));
    assert_eq!(check, ChangeCheck::Changed);
    assert!(!complete, "files changed while the MFT was read");
}

#[test]
fn unreadable_journal_does_not_mark_the_summary_incomplete() {
    let (complete, check) = checked_summary(Err(std::io::Error::other("no journal")), Ok(0));
    assert_eq!(check, ChangeCheck::Unknown);
    assert!(complete, "unknown is reported, not treated as a change");
}

#[test]
fn journal_recreated_during_the_scan_is_unknown() {
    let (complete, check) =
        checked_summary(at(100), Err(std::io::Error::other("journal recreated")));
    assert_eq!(check, ChangeCheck::Unknown);
    assert!(complete);
}
