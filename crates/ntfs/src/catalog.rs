//! Merges MFT records into one catalog keyed by base record, then rebuilds the
//! directory tree. Each file keeps only its best name (Win32 over POSIX over DOS
//! 8.3): the tree places a file under exactly one parent.

use std::{collections::VecDeque, ffi::OsString, ops::Range, sync::Mutex};

use timberstat_filesystem::{EntryKind, FileIdentity, FileTree, Metadata, NewEntry, NodeId};

use crate::{
    AttributeList, DataInfo, NtfsError, Record,
    fxhash::{FxHashMap, fx_map},
    reader::ROOT_RECORD,
};

/// Rank for a name that never appeared; lower ranks win.
const NO_NAME: u8 = u8::MAX;

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    /// Directory record that holds the chosen name.
    pub parent: u64,
    pub name: String,
    /// Sequence number of the base MFT record; forms the file reference with the key.
    sequence: u16,
    rank: u8,
    /// Other directories that also hold a name for this file (hard links).
    /// Boxed in `Option` because almost no file has a second directory.
    links: Option<Vec<u64>>,
    pub is_dir: bool,
    pub modified_unix_secs: Option<i64>,
    pub windows_attributes: Option<u32>,
    pub data: Option<DataInfo>,
    /// True once the unnamed `$DATA` piece at VCN 0 was seen. Only that piece carries
    /// the real logical and allocated sizes.
    sized: bool,
    /// Extension records that the base record's `$ATTRIBUTE_LIST` says belong to this file.
    listed: Option<Vec<u64>>,
}

/// Number of independently locked record buckets in a sharded catalog.
const SHARD_COUNT: usize = 32;

/// One bucket of the catalog: records whose key hashes to this bucket.
#[derive(Debug, Default)]
struct Shard {
    entries: FxHashMap<u64, CatalogEntry>,
    /// Every in-use record number received, as a bitset: one bit per record number
    /// (about 1.4 MiB for an 11-million-record MFT) instead of a hash set entry each.
    seen: SeenBits,
    /// Base records whose `$ATTRIBUTE_LIST` is stored in clusters and could not be read.
    unverified_lists: u64,
}

#[derive(Debug)]
pub struct Catalog {
    /// Used by callers inserting from one thread.
    serial: Shard,
    /// Buckets for insertion from many parser threads at once (`Catalog::sharded`).
    shards: Option<Vec<Mutex<Shard>>>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self::new()
    }
}

/// One bit per MFT record number.
#[derive(Debug, Default)]
struct SeenBits {
    words: Vec<u64>,
}

impl SeenBits {
    /// ORs another bitset into this one.
    fn merge(&mut self, other: &SeenBits) {
        if other.words.len() > self.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        for (word, extra) in self.words.iter_mut().zip(&other.words) {
            *word |= *extra;
        }
    }

    fn insert(&mut self, number: u64) {
        let Ok(index) = usize::try_from(number) else {
            return;
        };
        if index > u32::MAX as usize {
            return;
        }
        let word = index / 64;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        self.words[word] |= 1u64 << (index % 64);
    }

    fn contains(&self, number: u64) -> bool {
        let Ok(index) = usize::try_from(number) else {
            return false;
        };
        if index > u32::MAX as usize {
            return false;
        }
        self.words
            .get(index / 64)
            .is_some_and(|word| word & (1u64 << (index % 64)) != 0)
    }
}

/// Outcome of rebuilding the tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BuildStats {
    /// Entries placed under the root, not counting the root itself.
    pub placed: u64,
    /// In-use records with no path back to the root (for example, a deleted parent).
    pub orphans: u64,
    /// Placed entries whose attributes are incomplete: a listed extension record is
    /// missing, or a file's size is unknown. They are marked unreadable, which makes
    /// every ancestor's totals incomplete.
    pub unresolved: u64,
    /// Base records whose `$ATTRIBUTE_LIST` could not be read, so their pieces were not
    /// checked. Not counted as incomplete.
    pub unverified_lists: u64,
}

impl Shard {
    fn insert(&mut self, number: u64, record: Record) {
        if !record.in_use {
            return;
        }
        self.seen.insert(number);
        let key = if record.base != 0 {
            record.base
        } else {
            number
        };
        let entry = self.entries.entry(key).or_insert_with(|| CatalogEntry {
            parent: 0,
            name: String::new(),
            sequence: 0,
            rank: NO_NAME,
            links: None,
            is_dir: false,
            modified_unix_secs: None,
            windows_attributes: None,
            data: None,
            sized: false,
            listed: None,
        });
        entry.is_dir |= record.is_dir;
        if entry.modified_unix_secs.is_none() {
            entry.modified_unix_secs = record.modified_unix_secs;
        }
        if entry.windows_attributes.is_none() {
            entry.windows_attributes = record.windows_attributes;
        }
        for name in record.names {
            let rank = rank_of(name.namespace);
            if rank < entry.rank {
                if entry.rank != NO_NAME && entry.parent != name.parent {
                    entry.links.get_or_insert_with(Vec::new).push(entry.parent);
                }
                entry.rank = rank;
                entry.parent = name.parent;
                entry.name = name.name;
            } else if name.parent != entry.parent {
                entry.links.get_or_insert_with(Vec::new).push(name.parent);
            }
        }
        if let (Some(data), 0) = (record.data, record.data_lowest_vcn) {
            entry.data = Some(data);
            entry.sized = true;
        }
        if record.base == 0 {
            entry.sequence = record.sequence;
            match record.attribute_list {
                AttributeList::Absent => {}
                AttributeList::NonResident => self.unverified_lists += 1,
                AttributeList::Resident(list) => entry.listed.get_or_insert_with(Vec::new).extend(
                    list.iter()
                        .map(|piece| piece.segment)
                        .filter(|segment| *segment != number),
                ),
            }
        }
    }
}

/// Bucket chosen by the key a record folds into, so a base record and its extension
/// records always meet in the same shard.
fn shard_index(number: u64, record: &Record) -> usize {
    let key = if record.base != 0 {
        record.base
    } else {
        number
    };
    (key % SHARD_COUNT as u64) as usize
}

fn lock_shard(bucket: &Mutex<Shard>) -> std::sync::MutexGuard<'_, Shard> {
    bucket.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Catalog {
    pub fn new() -> Self {
        Self {
            serial: Shard::default(),
            shards: None,
        }
    }

    /// A catalog that accepts [`insert_shared`](Self::insert_shared) from many parser
    /// threads at once: record buckets are independently locked by record number.
    pub fn sharded() -> Self {
        let mut shards = Vec::with_capacity(SHARD_COUNT);
        for _ in 0..SHARD_COUNT {
            shards.push(Mutex::new(Shard::default()));
        }
        Self {
            serial: Shard::default(),
            shards: Some(shards),
        }
    }

    /// Adds one parsed record. Extension records are folded into their base record,
    /// so attributes split across records still count toward the base file. Sizes come
    /// only from the `$DATA` piece at VCN 0, whatever order the records arrive in.
    pub fn insert(&mut self, number: u64, record: Record) {
        match &mut self.shards {
            Some(shards) => {
                let index = shard_index(number, &record);
                lock_shard(&shards[index]).insert(number, record);
            }
            None => self.serial.insert(number, record),
        }
    }

    /// Adds one parsed record from any thread sharing `&Catalog`. Only a catalog from
    /// [`sharded`](Self::sharded) takes this path.
    pub fn insert_shared(&self, number: u64, record: Record) {
        let Some(shards) = &self.shards else {
            debug_assert!(false, "insert_shared needs Catalog::sharded()");
            return;
        };
        let index = shard_index(number, &record);
        lock_shard(&shards[index]).insert(number, record);
    }

    pub fn len(&self) -> usize {
        match &self.shards {
            Some(shards) => shards
                .iter()
                .map(|bucket| lock_shard(bucket).entries.len())
                .sum(),
            None => self.serial.entries.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Builds the tree from the root directory down, breadth-first.
    ///
    /// Consumes the catalog: each entry's name moves into its tree node instead of being
    /// cloned, which saves one allocation and copy per file on a ten-million-entry volume.
    pub fn into_tree(self, volume_name: &str) -> Result<(FileTree, BuildStats), NtfsError> {
        self.into_tree_with_serial(volume_name, 0)
    }

    /// Like [`into_tree`](Self::into_tree), and tags every file with its NTFS file
    /// reference (record number and sequence) under `volume_serial`, so a later USN
    /// journal read can match changes to nodes. Pass 0 to leave identities unset.
    pub fn into_tree_with_serial(
        self,
        volume_name: &str,
        volume_serial: u64,
    ) -> Result<(FileTree, BuildStats), NtfsError> {
        let shards: Vec<Shard> = match self.shards {
            Some(shards) => shards
                .into_iter()
                .map(|bucket| {
                    bucket
                        .into_inner()
                        .unwrap_or_else(|poison| poison.into_inner())
                })
                .collect(),
            None => vec![self.serial],
        };
        // Every in-use record number is needed to check the segments named by any file's
        // list, so the per-shard bitsets are merged once before placement.
        let mut seen = SeenBits::default();
        for shard in &shards {
            seen.merge(&shard.seen);
        }
        let total_entries: usize = shards.iter().map(|shard| shard.entries.len()).sum();
        // Every directory this file is linked from. The walk places the file under the
        // first one it reaches, so the result does not depend on record arrival order.
        // Pairs hold an index into `entries`, so placement never looks a file up again.
        let mut entries: Vec<CatalogEntry> = Vec::with_capacity(total_entries);
        let mut pairs: Vec<(u64, u64, u32)> = Vec::with_capacity(total_entries);
        let mut max_slot = ROOT_RECORD as usize + 1;
        let mut unverified_lists = 0u64;
        for shard in shards {
            unverified_lists += shard.unverified_lists;
            for (number, entry) in shard.entries {
                max_slot = max_slot.max(number as usize + 1);
                if number == ROOT_RECORD || entry.rank == NO_NAME {
                    continue;
                }
                let index = u32::try_from(entries.len())
                    .map_err(|_| NtfsError::Corrupt("catalog is larger than its record numbers"))?;
                pairs.push((entry.parent, number, index));
                if let Some(links) = &entry.links {
                    pairs.extend(links.iter().map(|parent| (*parent, number, index)));
                }
                entries.push(entry);
            }
        }
        let candidates = entries.len() as u64;
        pairs.sort_unstable_by_key(|a| (a.0, a.1));
        pairs.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);

        // Index the sorted pairs by parent record: one lookup per directory instead of a
        // binary search through ten million pairs.
        let mut ranges: FxHashMap<u64, Range<usize>> = fx_map();
        let mut start = 0usize;
        while start < pairs.len() {
            let parent = pairs[start].0;
            let mut end = start + 1;
            while end < pairs.len() && pairs[end].0 == parent {
                end += 1;
            }
            ranges.insert(parent, start..end);
            start = end;
        }

        let mut tree = FileTree::with_root(NewEntry {
            name: OsString::from(volume_name),
            kind: EntryKind::Directory,
            logical_size: 0,
            physical_size: Some(0),
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
        });

        // Dense map from record number to its node; `None` means not placed yet.
        let mut placed_as: Vec<Option<NodeId>> = vec![None; max_slot];
        placed_as[ROOT_RECORD as usize] = Some(NodeId::ROOT);

        let mut queue = VecDeque::from([ROOT_RECORD]);
        let mut placed: u64 = 0;
        let mut unresolved: u64 = 0;
        while let Some(parent_record) = queue.pop_front() {
            let Some(parent_node) = placed_as.get(parent_record as usize).copied().flatten() else {
                continue;
            };
            let Some(range) = ranges.get(&parent_record) else {
                continue;
            };
            for &(_, number, index) in &pairs[range.clone()] {
                let slot = number as usize;
                if slot >= placed_as.len() || placed_as[slot].is_some() {
                    continue;
                }
                let entry = &mut entries[index as usize];
                let broken = unresolved_entry(&seen, entry);
                if broken {
                    unresolved += 1;
                }
                let (kind, logical, allocated) = if entry.is_dir {
                    (EntryKind::Directory, 0, Some(0))
                } else {
                    let data = entry.data.unwrap_or_default();
                    (EntryKind::File, data.logical, Some(data.allocated))
                };
                let metadata = entry.metadata();
                let identity = (volume_serial != 0).then(|| FileIdentity {
                    volume: volume_serial,
                    file_id: (u64::from(entry.sequence) << 48) | number,
                });
                let node = tree.add_child(
                    parent_node,
                    NewEntry {
                        name: OsString::from(std::mem::take(&mut entry.name)),
                        kind,
                        logical_size: logical,
                        physical_size: allocated,
                        identity,
                        hardlink_duplicate: false,
                        unreadable: broken,
                        metadata,
                    },
                )?;
                placed_as[slot] = Some(node);
                placed += 1;
                if kind == EntryKind::Directory {
                    queue.push_back(number);
                }
            }
        }

        tree.roll_up();
        Ok((
            tree,
            BuildStats {
                placed,
                orphans: candidates - placed,
                unresolved,
                unverified_lists,
            },
        ))
    }
}

/// An entry is unresolved when a listed extension record never arrived, or when a
/// file has no VCN 0 `$DATA` piece, so its size is unknown.
fn unresolved_entry(seen: &SeenBits, entry: &CatalogEntry) -> bool {
    let size_unknown = !entry.is_dir && !entry.sized;
    let missing_piece = entry
        .listed
        .as_ref()
        .is_some_and(|segments| segments.iter().any(|segment| !seen.contains(*segment)));
    size_unknown || missing_piece
}

/// Win32 and combined names first, then POSIX, then DOS 8.3 as a last resort.
fn rank_of(namespace: u8) -> u8 {
    match namespace {
        1 | 3 => 0,
        0 => 1,
        _ => 2,
    }
}

impl CatalogEntry {
    fn metadata(&self) -> Metadata {
        Metadata {
            modified_unix_secs: self.modified_unix_secs,
            readonly: self.windows_attributes.is_some_and(|bits| bits & 0x1 != 0),
            unix_mode: None,
            windows_attributes: self.windows_attributes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ListEntry, NameEntry, Record};

    fn file_record(name: &str, data: Option<DataInfo>, base: u64) -> Record {
        Record {
            in_use: true,
            base,
            names: vec![NameEntry {
                parent: 5,
                namespace: 1,
                name: name.to_string(),
            }],
            data,
            ..Record::default()
        }
    }

    fn listed(segments: &[u64]) -> AttributeList {
        AttributeList::Resident(
            segments
                .iter()
                .map(|segment| ListEntry {
                    attr_type: 0x80,
                    lowest_vcn: 0,
                    segment: *segment,
                    named: false,
                })
                .collect(),
        )
    }

    fn sized(logical: u64) -> Option<DataInfo> {
        Some(DataInfo {
            logical,
            allocated: logical.next_multiple_of(4096),
        })
    }

    /// Base record 7 lists extension 8 (the VCN 0 piece) and 9 (a later piece).
    /// Extension 9 comes first in both orders below; the result must not change.
    fn split_file(order_extension_first: bool) -> Catalog {
        let base = Record {
            has_attribute_list: true,
            attribute_list: listed(&[7, 8, 9]),
            ..file_record("big.bin", None, 0)
        };
        let vcn0 = Record {
            in_use: true,
            base: 7,
            data_lowest_vcn: 0,
            data: sized(500_000),
            ..Record::default()
        };
        let later = Record {
            in_use: true,
            base: 7,
            data_lowest_vcn: 16,
            data: Some(DataInfo::default()),
            ..Record::default()
        };
        let mut catalog = Catalog::new();
        if order_extension_first {
            catalog.insert(9, later);
            catalog.insert(8, vcn0);
            catalog.insert(7, base);
        } else {
            catalog.insert(7, base);
            catalog.insert(8, vcn0);
            catalog.insert(9, later);
        }
        catalog
    }

    #[test]
    fn size_comes_from_the_vcn0_piece_in_any_order() {
        for extension_first in [true, false] {
            let catalog = split_file(extension_first);
            let (tree, stats) = catalog.into_tree("C:").unwrap();
            assert_eq!(stats.unresolved, 0, "all listed pieces arrived");
            let root = tree.node(NodeId::ROOT).unwrap().totals();
            assert_eq!(root.logical, 500_000);
            assert!(root.complete);
        }
    }

    #[test]
    fn missing_listed_piece_marks_the_file_and_its_ancestors_incomplete() {
        let base = Record {
            has_attribute_list: true,
            attribute_list: listed(&[7, 8]),
            ..file_record("big.bin", sized(1000), 0)
        };
        let mut catalog = Catalog::new();
        catalog.insert(7, base);
        // Extension 8 never arrives: its bytes were unreadable during the scan.
        let (tree, stats) = catalog.into_tree("C:").unwrap();
        assert_eq!(stats.placed, 1);
        assert_eq!(stats.unresolved, 1);
        assert!(!tree.node(NodeId::ROOT).unwrap().totals().complete);
    }

    #[test]
    fn file_without_a_vcn0_piece_has_unknown_size_and_is_incomplete() {
        let mut catalog = Catalog::new();
        let later_only = Record {
            data_lowest_vcn: 16,
            ..file_record("frag.bin", sized(1), 0)
        };
        catalog.insert(11, later_only);
        let (tree, stats) = catalog.into_tree("C:").unwrap();
        assert_eq!(stats.unresolved, 1);
        assert!(!tree.node(NodeId::ROOT).unwrap().totals().complete);
    }

    #[test]
    fn non_resident_list_is_counted_as_unverified_not_incomplete() {
        let mut catalog = Catalog::new();
        let base = Record {
            has_attribute_list: true,
            attribute_list: AttributeList::NonResident,
            ..file_record("sprawl.bin", sized(10), 0)
        };
        catalog.insert(12, base);
        let (tree, stats) = catalog.into_tree("C:").unwrap();
        assert_eq!(stats.unverified_lists, 1);
        assert_eq!(stats.unresolved, 0);
        assert!(tree.node(NodeId::ROOT).unwrap().totals().complete);
    }

    #[test]
    fn plain_files_are_complete() {
        let mut catalog = Catalog::new();
        catalog.insert(13, file_record("a.txt", sized(10), 0));
        let (tree, stats) = catalog.into_tree("C:").unwrap();
        assert_eq!(
            stats,
            BuildStats {
                placed: 1,
                orphans: 0,
                unresolved: 0,
                unverified_lists: 0
            }
        );
        assert!(tree.node(NodeId::ROOT).unwrap().totals().complete);
    }

    #[test]
    fn standard_information_reaches_the_tree_metadata() {
        let mut record = file_record("dated.txt", sized(10), 0);
        record.modified_unix_secs = Some(951_782_400);
        record.windows_attributes = Some(0x1 | 0x2); // readonly + hidden
        let mut catalog = Catalog::new();
        catalog.insert(13, record);
        let (tree, _) = catalog.into_tree("C:").unwrap();
        let node = tree.node(NodeId::from_index(1).unwrap()).unwrap();
        let metadata = node.metadata();
        assert_eq!(metadata.modified_unix_secs, Some(951_782_400));
        assert_eq!(metadata.windows_attributes, Some(0x3));
        assert!(metadata.readonly);
        assert!(metadata.is_hidden_attribute());
    }

    #[test]
    fn alternate_names_in_the_same_folder_are_not_hard_links() {
        let mut record = file_record("Long Name.txt", sized(10), 0);
        record.names.push(NameEntry {
            parent: 5,
            namespace: 2,
            name: "LONGNA~1.TXT".to_string(),
        });
        record.names.reverse();
        let mut catalog = Catalog::new();
        catalog.insert(14, record);
        let entry = &catalog.serial.entries[&14];
        assert!(entry.links.is_none(), "same folder is not a second link");
        assert_eq!(entry.name, "Long Name.txt", "Win32 name wins over DOS");
    }

    fn flatten(tree: &FileTree) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![tree.root()];
        while let Some(id) = stack.pop() {
            let node = tree.node(id).unwrap();
            let totals = node.totals();
            out.push(format!(
                "{}|{:?}|{}|{}|{}",
                tree.name(id).unwrap().to_string_lossy(),
                node.kind(),
                totals.logical,
                totals.files,
                totals.directories
            ));
            stack.extend(tree.children(id));
        }
        out.sort();
        out
    }

    #[test]
    fn identities_carry_the_mft_file_reference_and_volume_serial() {
        let mut record = file_record("tagged.txt", sized(10), 0);
        record.sequence = 9;
        let mut catalog = Catalog::new();
        catalog.insert(14, record);
        let (tree, _) = catalog.into_tree_with_serial("C:", 77).unwrap();
        let child = tree.children(NodeId::ROOT).next().unwrap();
        assert_eq!(
            tree.node(child).unwrap().identity(),
            Some(FileIdentity {
                volume: 77,
                file_id: (9u64 << 48) | 14,
            })
        );
    }

    #[test]
    fn sharded_catalog_builds_the_same_tree_as_a_serial_one() {
        let records: Vec<(u64, Record)> = (7u64..=20)
            .map(|number| {
                (
                    number,
                    file_record(&format!("f{number}.txt"), sized(number), 5),
                )
            })
            .collect();
        let mut serial = Catalog::new();
        for (number, record) in &records {
            serial.insert(*number, record.clone());
        }
        let serial_count = serial.len();
        let (serial_tree, serial_stats) = serial.into_tree("C:").unwrap();

        let sharded = Catalog::sharded();
        std::thread::scope(|scope| {
            for chunk in records.chunks(3) {
                let sharded = &sharded;
                scope.spawn(move || {
                    for (number, record) in chunk {
                        sharded.insert_shared(*number, record.clone());
                    }
                });
            }
        });
        assert_eq!(sharded.len(), serial_count);
        let (sharded_tree, sharded_stats) = sharded.into_tree("C:").unwrap();
        assert_eq!(sharded_stats, serial_stats);
        assert_eq!(flatten(&sharded_tree), flatten(&serial_tree));
    }

    #[test]
    fn seen_bits_track_numbers_across_words() {
        let mut bits = SeenBits::default();
        for number in [0, 63, 64, 1_000_000] {
            bits.insert(number);
        }
        for number in [0, 63, 64, 1_000_000] {
            assert!(bits.contains(number), "missing {number}");
        }
        for number in [1, 62, 65, 999_999] {
            assert!(!bits.contains(number), "unexpected {number}");
        }
    }
}
