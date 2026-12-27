//! Live snapshots during a walk: the hook a caller passes, and the coordinator's bookkeeping
//! that decides when the partly built tree is handed over.

use std::time::{Duration, Instant};

use timberstat_filesystem::FileTree;

use crate::types::Cadence;

/// A live-snapshot request: how often to snapshot and what to do with each snapshot.
/// `snapshot` gets the tree with its subtree totals already rolled up. It runs on the
/// scanning thread, so it must hand the tree off quickly (or copy only what it needs).
pub struct LiveHook<'a> {
    pub cadence: Cadence,
    pub snapshot: &'a mut dyn FnMut(&mut FileTree),
}

/// A snapshot sums the whole tree, so its cost grows with the scan. Waiting this many times
/// that cost before the next one keeps snapshots near a twentieth of the scan's time. On a
/// ten-million-entry drive a full sum is tens of milliseconds, so a tenth would add seconds.
const COST_SHARE: u32 = 19;

/// Live-hook bookkeeping kept by the coordinator.
pub(crate) struct LiveState<'a> {
    pub(crate) hook: LiveHook<'a>,
    pub(crate) last: Instant,
    /// How long the last snapshot took to produce.
    pub(crate) cost: Duration,
    pub(crate) dirty: bool,
}

impl LiveState<'_> {
    pub(crate) fn gap(&self) -> Duration {
        let gap = match self.hook.cadence {
            Cadence::Interval(gap) | Cadence::OnFolder { min_gap: gap } => gap,
        };
        gap.max(self.cost * COST_SHARE)
    }
}

/// Marks that a folder finished, so the next live snapshot has something new to show.
pub(crate) fn note_folder(live: &mut Option<LiveState<'_>>) {
    if let Some(live) = live.as_mut() {
        live.dirty = true;
    }
}

/// Takes a live snapshot when one is due: something changed and the gap has passed.
pub(crate) fn emit_if_due(tree: &mut FileTree, live: &mut Option<LiveState<'_>>) {
    let Some(live) = live.as_mut() else {
        return;
    };
    if !live.dirty || live.last.elapsed() < live.gap() {
        return;
    }
    let started = Instant::now();
    tree.roll_up();
    (live.hook.snapshot)(tree);
    live.last = Instant::now();
    live.cost = live.last - started;
    live.dirty = false;
    tracing::debug!(
        cost_ms = live.cost.as_secs_f64() * 1_000.0,
        gap_ms = live.gap().as_secs_f64() * 1_000.0,
        entries = tree.len(),
        "live snapshot"
    );
}
