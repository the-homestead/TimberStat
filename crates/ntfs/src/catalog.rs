//! Merges MFT records into one catalog keyed by base record, then rebuilds the
//! directory tree. Each file keeps only its best name (Win32 over POSIX over DOS
//! 8.3): the tree places a file under exactly one parent.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
};

use timberstat_filesystem::{EntryKind, FileTree, Metadata, NewEntry, NodeId};

use crate::{AttributeList, DataInfo, NtfsError, Record, reader::ROOT_RECORD};

/// Rank for a name that never appeared; lower ranks win.
const NO_NAME: u8 = u8::MAX;

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    /// Directory record that holds the chosen name.
    pub parent: u64,
    pub name: String,
    rank: u8,
    /// Other directories that also hold a name for this file (hard links).
    links: Vec<u64>,
    pub is_dir: bool,
    pub modified_unix_secs: Option<i64>,
    pub windows_attributes: Option<u32>,
    pub data: Option<DataInfo>,
    /// True once the unnamed `$DATA` piece at VCN 0 was seen. Only that piece carries
    /// the real logical and allocated sizes.
    sized: bool,
    /// Extension records that the base record's `$ATTRIBUTE_LIST` says belong to this file.
    listed: Vec<u64>,
}

#[derive(Debug, Default)]
pub struct Catalog {
    entries: HashMap<u64, CatalogEntry>,
    /// Every in-use record number received, to check the segments named by a list.
    seen: HashSet<u64>,
    /// Base records whose `$ATTRIBUTE_LIST` is stored in clusters and could not be read.
    unverified_lists: u64,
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

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one parsed record. Extension records are folded into their base record,
    /// so attributes split across records still count toward the base file. Sizes come
    /// only from the `$DATA` piece at VCN 0, whatever order the records arrive in.
    pub fn insert(&mut self, number: u64, record: Record) {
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
            rank: NO_NAME,
            links: Vec::new(),
            is_dir: false,
            modified_unix_secs: None,
            windows_attributes: None,
            data: None,
            sized: false,
            listed: Vec::new(),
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
                if entry.rank != NO_NAME {
                    entry.links.push(entry.parent);
                }
                entry.rank = rank;
                entry.parent = name.parent;
                entry.name = name.name;
            } else {
                entry.links.push(name.parent);
            }
        }
        if let (Some(data), 0) = (record.data, record.data_lowest_vcn) {
            entry.data = Some(data);
            entry.sized = true;
        }
        if record.base == 0 {
            match record.attribute_list {
                AttributeList::Absent => {}
                AttributeList::NonResident => self.unverified_lists += 1,
                AttributeList::Resident(list) => entry.listed.extend(
                    list.iter()
                        .map(|piece| piece.segment)
                        .filter(|segment| *segment != number),
                ),
            }
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Builds the tree from the root directory down, breadth-first.
    pub fn into_tree(&self, volume_name: &str) -> Result<(FileTree, BuildStats), NtfsError> {
        // Every directory this file is linked from. The walk places the file under the
        // first one it reaches, so the result does not depend on record arrival order.
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        for (number, entry) in &self.entries {
            if *number == ROOT_RECORD || entry.rank == NO_NAME {
                continue;
            }
            pairs.push((entry.parent, *number));
            pairs.extend(entry.links.iter().map(|parent| (*parent, *number)));
        }
        pairs.sort_unstable();
        pairs.dedup();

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
        let slots = self.entries.keys().max().map_or(0, |max| *max as usize + 1);
        let mut placed_as: Vec<Option<NodeId>> = vec![None; slots.max(ROOT_RECORD as usize + 1)];
        placed_as[ROOT_RECORD as usize] = Some(NodeId::ROOT);

        let mut queue = VecDeque::from([ROOT_RECORD]);
        let mut placed: u64 = 0;
        let mut unresolved: u64 = 0;
        while let Some(parent_record) = queue.pop_front() {
            let Some(parent_node) = placed_as.get(parent_record as usize).copied().flatten() else {
                continue;
            };
            let start = pairs.partition_point(|pair| pair.0 < parent_record);
            for &(_, number) in pairs[start..]
                .iter()
                .take_while(|pair| pair.0 == parent_record)
            {
                let slot = number as usize;
                if slot >= placed_as.len() || placed_as[slot].is_some() {
                    continue;
                }
                let entry = &self.entries[&number];
                let broken = self.is_unresolved(entry);
                if broken {
                    unresolved += 1;
                }
                let (kind, logical, allocated) = if entry.is_dir {
                    (EntryKind::Directory, 0, Some(0))
                } else {
                    let data = entry.data.unwrap_or_default();
                    (EntryKind::File, data.logical, Some(data.allocated))
                };
                let node = tree.add_child(
                    parent_node,
                    NewEntry {
                        name: OsString::from(&entry.name),
                        kind,
                        logical_size: logical,
                        physical_size: allocated,
                        identity: None,
                        hardlink_duplicate: false,
                        unreadable: broken,
                        metadata: entry.metadata(),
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
        let candidates = self
            .entries
            .iter()
            .filter(|(number, entry)| **number != ROOT_RECORD && entry.rank != NO_NAME)
            .count() as u64;
        Ok((
            tree,
            BuildStats {
                placed,
                orphans: candidates - placed,
                unresolved,
                unverified_lists: self.unverified_lists,
            },
        ))
    }

    /// An entry is unresolved when a listed extension record never arrived, or when a
    /// file has no VCN 0 `$DATA` piece, so its size is unknown.
    fn is_unresolved(&self, entry: &CatalogEntry) -> bool {
        let size_unknown = !entry.is_dir && !entry.sized;
        size_unknown
            || entry
                .listed
                .iter()
                .any(|segment| !self.seen.contains(segment))
    }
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
}
