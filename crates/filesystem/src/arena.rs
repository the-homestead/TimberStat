//! Append-only node storage in fixed-size chunks.
//!
//! A single `Vec<Node>` that grows to ten million nodes doubles to sixteen million
//! slots (2.8 GiB for 168-byte nodes), wastes the difference and copies gigabytes
//! while growing. Chunks remove the copies and cap the waste at one chunk. Indexing
//! is still by position (`NodeId::index`), so callers are unchanged.

use std::ops::{Index, IndexMut};

use crate::node::{Node, NodeId};

/// Nodes per chunk: 65 536 × 168 bytes is about 11 MiB per full chunk.
const CHUNK_NODES: usize = 1 << 16;
const CHUNK_MASK: usize = CHUNK_NODES - 1;
/// Capacity of the first chunk, so a small scan does not reserve a full chunk.
const FIRST_CHUNK: usize = 1024;

#[derive(Debug, Clone)]
pub(crate) struct NodeArena {
    chunks: Vec<Vec<Node>>,
}

impl NodeArena {
    /// An arena holding `root` as node zero.
    pub(crate) fn new(root: Node) -> Self {
        let mut first = Vec::with_capacity(FIRST_CHUNK);
        first.push(root);
        Self {
            chunks: vec![first],
        }
    }

    pub(crate) fn len(&self) -> usize {
        // Every chunk except the last is full.
        match self.chunks.len() {
            0 => 0,
            n => (n - 1) * CHUNK_NODES + self.chunks[n - 1].len(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn get(&self, index: usize) -> Option<&Node> {
        self.chunks
            .get(index >> 16)
            .and_then(|chunk| chunk.get(index & CHUNK_MASK))
    }

    pub(crate) fn get_mut(&mut self, index: usize) -> Option<&mut Node> {
        self.chunks
            .get_mut(index >> 16)
            .and_then(|chunk| chunk.get_mut(index & CHUNK_MASK))
    }

    /// Appends a node at the end; its index is the previous [`len`](Self::len).
    pub(crate) fn push(&mut self, node: Node) {
        let needs_chunk = self
            .chunks
            .last()
            .is_none_or(|chunk| chunk.len() == CHUNK_NODES);
        if needs_chunk {
            let capacity = if self.chunks.is_empty() {
                FIRST_CHUNK
            } else {
                CHUNK_NODES
            };
            self.chunks.push(Vec::with_capacity(capacity));
        }
        if let Some(chunk) = self.chunks.last_mut() {
            chunk.push(node);
        }
    }

    /// Appends `id` as the last child of `parent_index`: links the old last child's
    /// `next_sibling` to it and updates the parent's child pointers.
    ///
    /// The caller has checked that `parent_index` is a directory. `id` is not in the
    /// arena yet and must equal `self.len()`.
    pub(crate) fn link_child(&mut self, parent_index: usize, id: NodeId) {
        let (chunk, offset) = (parent_index >> 16, parent_index & CHUNK_MASK);
        let Some(last) = self.chunks[chunk][offset].last_child else {
            let parent = &mut self.chunks[chunk][offset];
            parent.first_child = Some(id);
            parent.last_child = Some(id);
            return;
        };
        self.chunks[chunk][offset].last_child = Some(id);
        let (last_chunk, last_offset) = (last.index() >> 16, last.index() & CHUNK_MASK);
        if last_chunk == chunk {
            // `last` and the parent are different nodes, so the chunk splits into two
            // disjoint halves around the parent's offset.
            let (before, after) = self.chunks[chunk].split_at_mut(offset);
            if last_offset < offset {
                before[last_offset].next_sibling = Some(id);
            } else {
                after[last_offset - offset].next_sibling = Some(id);
            }
        } else {
            self.chunks[last_chunk][last_offset].next_sibling = Some(id);
        }
    }

    /// Removes `id` from the child list of the directory at `parent_index`.
    pub(crate) fn unlink_child(&mut self, parent_index: usize, id: NodeId) {
        let next = self.get(id.index()).and_then(|node| node.next_sibling);
        let mut previous: Option<NodeId> = None;
        let mut cursor = self.get(parent_index).and_then(|node| node.first_child);
        while let Some(current) = cursor {
            if current == id {
                break;
            }
            previous = Some(current);
            cursor = self.get(current.index()).and_then(|node| node.next_sibling);
        }
        match previous {
            Some(prev) => {
                if let Some(node) = self.get_mut(prev.index()) {
                    node.next_sibling = next;
                }
            }
            None => {
                if let Some(parent) = self.get_mut(parent_index) {
                    parent.first_child = next;
                }
            }
        }
        if self.get(parent_index).and_then(|node| node.last_child) == Some(id)
            && let Some(parent) = self.get_mut(parent_index)
        {
            parent.last_child = previous;
        }
        if let Some(node) = self.get_mut(id.index()) {
            node.next_sibling = None;
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Node> {
        self.chunks.iter().flat_map(|chunk| chunk.iter())
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        self.chunks.iter_mut().flat_map(|chunk| chunk.iter_mut())
    }
}

impl Index<usize> for NodeArena {
    type Output = Node;

    fn index(&self, index: usize) -> &Node {
        assert!(
            index >> 16 < self.chunks.len(),
            "node index {index} out of range"
        );
        &self.chunks[index >> 16][index & CHUNK_MASK]
    }
}

impl IndexMut<usize> for NodeArena {
    fn index_mut(&mut self, index: usize) -> &mut Node {
        assert!(
            index >> 16 < self.chunks.len(),
            "node index {index} out of range"
        );
        &mut self.chunks[index >> 16][index & CHUNK_MASK]
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use crate::{EntryKind, Metadata, node::Totals};

    fn node(n: usize) -> Node {
        Node {
            name: crate::node::NodeName::new(OsString::from(format!("n{n}"))),
            parent: None,
            first_child: None,
            last_child: None,
            next_sibling: None,
            kind: EntryKind::File,
            logical_size: n as u64,
            physical_size: None,
            identity: None,
            hardlink_duplicate: false,
            unreadable: false,
            metadata: Metadata::default(),
            totals: Totals::default(),
            detached: false,
        }
    }

    #[test]
    fn push_and_index_across_a_chunk_boundary() {
        let mut arena = NodeArena::new(node(0));
        let total = CHUNK_NODES + 5;
        for n in 1..total {
            arena.push(node(n));
        }
        assert_eq!(arena.len(), total);
        assert_eq!(arena[0].name(), "n0");
        assert_eq!(
            arena[CHUNK_NODES - 1].logical_size,
            (CHUNK_NODES - 1) as u64
        );
        assert_eq!(arena[CHUNK_NODES].logical_size, CHUNK_NODES as u64);
        assert_eq!(arena[total - 1].logical_size, (total - 1) as u64);
        assert!(arena.get(total).is_none());
        arena[CHUNK_NODES].logical_size = 42;
        assert_eq!(arena.get_mut(CHUNK_NODES).unwrap().logical_size, 42);
        assert_eq!(arena.iter_mut().count(), total);
        assert_eq!(arena.iter().count(), total);
    }
}
