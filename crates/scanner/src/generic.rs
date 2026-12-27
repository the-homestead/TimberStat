use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    hash::{BuildHasher, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use timberstat_filesystem::{EntryKind, FileIdentity, FileTree, NewEntry, NodeId, ScanProvenance};

use crate::{
    FileSystemScanner,
    live::{LiveHook, LiveState, emit_if_due, note_folder},
    platform::{device_of, metadata_of, physical_of},
    types::{
        Cadence, CancelToken, ScanError, ScanMethod, ScanOptions, ScanOutput, ScanProgress,
        ScanReport,
    },
    walk::{DirHandle, Item, Job, Listing, RawEntry, list_directory, listing_buffer},
};

/// Progress is reported every this many entries.
const PROGRESS_INTERVAL: u64 = 4096;

/// Slots per listing thread in each bounded queue. Small on purpose: the depth caps how
/// many jobs and listings can be buffered, so memory in flight stays flat while the
/// coordinator is busy.
const QUEUE_PER_WORKER: usize = 2;
/// How long a paused walk sleeps before it checks for cancellation again.
const PAUSE_POLL: Duration = Duration::from_millis(50);

/// Portable `std::fs` traversal. Metadata only; never opens file contents.
///
/// Directories are listed on worker threads (see [`ScanOptions::threads`]). A
/// single coordinator thread builds the tree in arrival order, so tree ids, the
/// hard-link set and the report are only ever touched from one place.
#[derive(Debug, Clone, Copy, Default)]
pub struct GenericScanner;

impl FileSystemScanner for GenericScanner {
    fn method(&self) -> ScanMethod {
        ScanMethod::GenericTraversal
    }

    fn scan(
        &self,
        root: &Path,
        options: &ScanOptions,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanOutput, ScanError> {
        scan_generic(root, options, cancel, progress, None)
    }
}

/// Walks `root` with `options` and hands live snapshots to `hook` on the `cadence`.
/// The final result is the same tree [`GenericScanner`] returns for those options.
pub fn scan_live(
    root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
    hook: LiveHook<'_>,
) -> Result<ScanOutput, ScanError> {
    scan_generic(root, options, cancel, progress, Some(hook))
}

fn scan_generic(
    root: &Path,
    options: &ScanOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(ScanProgress),
    hook: Option<LiveHook<'_>>,
) -> Result<ScanOutput, ScanError> {
    // The root is followed, so a link to a directory can be scanned as the root itself.
    let root_meta = fs::metadata(root).map_err(|source| ScanError::RootUnavailable {
        path: root.to_path_buf(),
        source,
    })?;
    if !root_meta.is_dir() {
        return Err(ScanError::RootNotDirectory(root.to_path_buf()));
    }
    check_cancel(cancel)?;
    let normalized_options = options.normalized();
    let options = &normalized_options;

    let root_name = root
        .file_name()
        .map_or_else(|| root.as_os_str().to_os_string(), OsStr::to_os_string);
    let tree = FileTree::with_root(NewEntry {
        name: root_name,
        kind: EntryKind::Directory,
        logical_size: 0,
        physical_size: physical_of(&root_meta, EntryKind::Directory),
        identity: None,
        hardlink_duplicate: false,
        unreadable: false,
        metadata: metadata_of(&root_meta),
    });
    let mut coordinator = Coordinator {
        tree,
        report: ScanReport::new(),
        seen_identities: HashSet::with_hasher(FxBuildHasher),
        directories_read: 0,
        root_device: device_of(&root_meta),
        root_volume: root_volume(root, &root_meta),
        root_path: root.to_path_buf(),
        options,
        slow_trace_ms: std::env::var("TIMBERSTAT_SLOW_MS")
            .ok()
            .and_then(|value| value.parse().ok()),
    };

    // Both queues are bounded. A full result queue parks the workers, so listings cannot
    // outrun the coordinator. The coordinator never blocks on the job queue (see
    // `dispatch`): jobs it cannot place yet wait in `waiting`. That keeps the two bounds
    // deadlock-free, because the coordinator is always free to drain results.
    let workers = options.worker_count();
    let depth = workers * QUEUE_PER_WORKER;
    let (job_tx, job_rx) = mpsc::sync_channel::<Job>(depth);
    let job_rx = Mutex::new(job_rx);
    let (result_tx, result_rx) = mpsc::sync_channel::<Listing>(depth);
    let jobs = &job_rx;

    // The closure takes ownership of the job sender. Dropping it when the closure
    // returns is what lets the workers exit, so the scope can join them.
    let walked = thread::scope(move |scope| -> Result<Coordinator<'_>, ScanError> {
        for _ in 0..workers {
            let results = result_tx.clone();
            scope.spawn(move || worker(jobs, results, options, cancel));
        }
        drop(result_tx);

        // Jobs not yet accepted by the bounded job queue. Counted in `outstanding`.
        // A stack: depth-first keeps the open parent-handle frontier at tree depth, where
        // breadth-first would hold a handle for every folder of the current level.
        let mut waiting: Vec<Job> = Vec::new();
        waiting.push(Job {
            dir_id: NodeId::ROOT,
            name: None,
            path: Some(root.to_path_buf()),
            parent: None,
        });
        let mut outstanding: usize = 1;
        let mut queued: Vec<Job> = Vec::new();
        let mut live = hook.map(|hook| LiveState {
            hook,
            last: Instant::now(),
            cost: Duration::ZERO,
            dirty: false,
        });
        // A clock-driven hook wakes the loop when no folder finishes; otherwise the loop
        // blocks until a folder completes.
        let tick = match live.as_ref().map(|live| live.hook.cadence) {
            Some(Cadence::Interval(gap)) => Some(gap),
            _ => None,
        };
        let mut wait_ns: u128 = 0;
        let mut apply_ns: u128 = 0;
        let mut live_ns: u128 = 0;
        let mut list_ms_sum: u64 = 0;
        let mut max_list_ms: u64 = 0;
        while outstanding > 0 {
            check_cancel(cancel)?;
            // Paused walks hand out no new work; listings already in flight still finish.
            if !options.pause.is_paused() {
                dispatch(&job_tx, &mut waiting)?;
            }
            // Nothing in flight: either paused with work waiting, so sleep until resume or
            // cancel, or nothing left at all.
            if outstanding == waiting.len() {
                options.pause.wait_while_paused(PAUSE_POLL);
                continue;
            }
            // A clock-driven live hook wakes the loop even when no folder finishes.
            let wait_started = Instant::now();
            let received = match tick {
                Some(gap) => match result_rx.recv_timeout(gap) {
                    Ok(listing) => Some(listing),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(ScanError::WorkersStopped);
                    }
                },
                None => Some(result_rx.recv().map_err(|_| ScanError::WorkersStopped)?),
            };
            wait_ns += wait_started.elapsed().as_nanos();
            if let Some(listing) = received {
                list_ms_sum += listing.list_ms;
                max_list_ms = max_list_ms.max(listing.list_ms);
                outstanding -= 1;
                let apply_started = Instant::now();
                coordinator.apply(listing, cancel, progress, &mut queued)?;
                outstanding += queued.len();
                waiting.append(&mut queued);
                note_folder(&mut live);
                apply_ns += apply_started.elapsed().as_nanos();
            }
            let live_started = Instant::now();
            emit_if_due(&mut coordinator.tree, &mut live);
            live_ns += live_started.elapsed().as_nanos();
        }
        let wait_ms = wait_ns as f64 / 1e6;
        let apply_ms = apply_ns as f64 / 1e6;
        let live_ms = live_ns as f64 / 1e6;
        tracing::info!(
            entries = coordinator.report.entries_visited,
            directories = coordinator.directories_read,
            wait_ms = format_args!("{wait_ms:.1}"),
            apply_ms = format_args!("{apply_ms:.1}"),
            live_ms = format_args!("{live_ms:.1}"),
            list_ms_sum = list_ms_sum,
            max_list_ms = max_list_ms,
            "walk breakdown"
        );
        if std::env::var_os("TIMBERSTAT_SCAN_STATS").is_some() {
            eprintln!(
                "STATS wait_ms={wait_ms:.1} apply_ms={apply_ms:.1} live_ms={live_ms:.1} list_ms_sum={list_ms_sum} max_list_ms={max_list_ms} dirs={}",
                coordinator.directories_read,
            );
        }
        progress(ScanProgress {
            entries_visited: coordinator.report.entries_visited,
            directories_read: coordinator.directories_read,
        });
        // The final progress callback may itself request cancellation.
        check_cancel(cancel)?;
        Ok(coordinator)
    });

    let mut coordinator = walked?;
    coordinator.tree.roll_up();
    coordinator
        .tree
        .set_provenance(ScanProvenance::now(ScanMethod::GenericTraversal, root));
    Ok(ScanOutput {
        tree: coordinator.tree,
        report: coordinator.report,
    })
}

/// Moves waiting jobs into the job queue until it is full. Never blocks: whatever does
/// not fit stays in `waiting` for the next pass. Pops from the back (depth-first).
fn dispatch(jobs: &mpsc::SyncSender<Job>, waiting: &mut Vec<Job>) -> Result<(), ScanError> {
    while let Some(job) = waiting.pop() {
        match jobs.try_send(job) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(job)) => {
                waiting.push(job);
                break;
            }
            Err(mpsc::TrySendError::Disconnected(_)) => return Err(ScanError::WorkersStopped),
        }
    }
    Ok(())
}

/// Pulls directories off the shared queue and sends back their listings until
/// the queue closes.
fn worker(
    jobs: &Mutex<mpsc::Receiver<Job>>,
    results: mpsc::SyncSender<Listing>,
    options: &ScanOptions,
    cancel: &CancelToken,
) {
    // One reusable listing buffer per worker thread, not one per folder.
    let mut buffer = listing_buffer();
    loop {
        let job = match jobs.lock() {
            Ok(receiver) => receiver.recv(),
            Err(_) => break,
        };
        let Ok(job) = job else { break };
        let started = Instant::now();
        let mut listing = list_directory(job, options, cancel, &mut buffer);
        listing.list_ms = started.elapsed().as_millis() as u64;
        if results.send(listing).is_err() {
            break;
        }
    }
}

/// Owns everything that must be updated in one place: the tree, the hard-link
/// set, and the report. Runs on the scanning thread only.
struct Coordinator<'a> {
    tree: FileTree,
    report: ScanReport,
    seen_identities: HashSet<FileIdentity, FxBuildHasher>,
    directories_read: u64,
    root_device: Option<u64>,
    /// Names the volume in each file's identity. Unix entries carry their own device.
    root_volume: u64,
    /// The scan root as it was given, so a failed folder below it can still report a path.
    root_path: PathBuf,
    options: &'a ScanOptions,
    /// When set, slow folders are printed to stderr for profiling.
    slow_trace_ms: Option<u64>,
}

impl Coordinator<'_> {
    /// Adds one listing to the tree and queues any subdirectories it found.
    fn apply(
        &mut self,
        listing: Listing,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(ScanProgress),
        queued: &mut Vec<Job>,
    ) -> Result<(), ScanError> {
        let Listing {
            dir_id,
            dir_path,
            skipped,
            handle,
            items,
            list_ms,
        } = listing;
        let item_count = items.as_ref().map_or(0, Vec::len);
        if list_ms >= 50 || self.slow_trace_ms.is_some_and(|limit| list_ms >= limit) {
            let path = dir_path
                .as_ref()
                .cloned()
                .unwrap_or_else(|| self.dir_path(dir_id));
            tracing::debug!(
                millis = list_ms,
                entries = item_count,
                path = %path.display(),
                "slow directory listing"
            );
            if self.slow_trace_ms.is_some_and(|limit| list_ms >= limit) {
                eprintln!(
                    "SLOW millis={list_ms} entries={item_count} path={}",
                    path.display()
                );
            }
        }
        self.report.entries_visited += skipped;

        let items = match items {
            Ok(items) => {
                self.directories_read += 1;
                items
            }
            Err(source) => {
                self.tree.mark_unreadable(dir_id)?;
                let path = dir_path.unwrap_or_else(|| self.dir_path(dir_id));
                self.report.push_issue(&path, source);
                return Ok(());
            }
        };

        check_cancel(cancel)?;
        for item in items {
            self.report.entries_visited += 1;
            if self
                .report
                .entries_visited
                .is_multiple_of(PROGRESS_INTERVAL)
            {
                check_cancel(cancel)?;
                progress(ScanProgress {
                    entries_visited: self.report.entries_visited,
                    directories_read: self.directories_read,
                });
            }
            match item {
                Item::Entry(raw) => self.add_entry(dir_id, raw, queued, handle.as_ref())?,
                Item::Failed { path, source } => {
                    // An entry we cannot see means this directory's totals are incomplete.
                    self.tree.mark_unreadable(dir_id)?;
                    self.report.push_issue(&path, source);
                }
            }
        }
        check_cancel(cancel)?;
        Ok(())
    }

    fn add_entry(
        &mut self,
        dir_id: NodeId,
        raw: RawEntry,
        queued: &mut Vec<Job>,
        parent_handle: Option<&Arc<DirHandle>>,
    ) -> Result<(), ScanError> {
        let mut physical = raw.physical;
        let mut identity = None;
        let mut hardlink_duplicate = false;
        if let Some(file_id) = raw.file_id {
            let id = FileIdentity {
                volume: raw.device.unwrap_or(self.root_volume),
                file_id,
            };
            identity = Some(id);
            // A later link to a file already charged takes no space of its own.
            if self.options.track_hardlinks && !self.seen_identities.insert(id) {
                hardlink_duplicate = true;
                physical = Some(0);
                self.report.hardlink_duplicates += 1;
            }
        }
        let mut descend = raw.kind == EntryKind::Directory;
        if descend
            && !self.options.cross_mount_points
            && raw.device.is_some()
            && raw.device != self.root_device
        {
            descend = false;
            self.report.mount_points_skipped += 1;
        }

        let job_name = descend.then(|| raw.name.clone());
        let child = self.tree.add_child(
            dir_id,
            NewEntry {
                name: raw.name,
                kind: raw.kind,
                logical_size: raw.logical,
                physical_size: physical,
                identity,
                hardlink_duplicate,
                unreadable: false,
                metadata: raw.metadata,
            },
        )?;

        if let Some(name) = job_name {
            queued.push(Job {
                dir_id: child,
                name: Some(name),
                path: raw.path,
                parent: parent_handle.cloned(),
            });
        }
        Ok(())
    }

    /// Full path of a folder below the scan root, from the tree's names. Only used when a
    /// listing fails and the job carried no path of its own.
    fn dir_path(&self, id: NodeId) -> PathBuf {
        if id == NodeId::ROOT {
            return self.root_path.clone();
        }
        let mut parts: Vec<_> = Vec::new();
        let mut current = Some(id);
        while let Some(node_id) = current {
            if node_id == NodeId::ROOT {
                break;
            }
            let Some(node) = self.tree.node(node_id) else {
                break;
            };
            let Some(name) = self.tree.name(node_id) else {
                break;
            };
            parts.push(name.to_os_string());
            current = node.parent();
        }
        let mut path = self.root_path.clone();
        for part in parts.iter().rev() {
            path.push(part);
        }
        path
    }
}

/// The volume serial on Windows, read once per scan; the root's device on Unix.
fn root_volume(root: &Path, root_meta: &fs::Metadata) -> u64 {
    #[cfg(windows)]
    {
        let _ = root_meta;
        timberstat_diskprobe::dir_list::volume_serial(root).unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        device_of(root_meta).unwrap_or(0)
    }
}

/// FxHash: a small non-cryptographic hasher for the hard-link set. The coordinator
/// inserts one identity per file, so the default SipHash cost is measurable on a
/// million-file scan; these keys are local file IDs, not attacker-supplied.
#[derive(Default)]
struct FxBuildHasher;

impl BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;

    fn build_hasher(&self) -> FxHasher {
        FxHasher::default()
    }
}

#[derive(Default)]
struct FxHasher {
    hash: u64,
}

impl FxHasher {
    const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(Self::SEED);
    }
}

impl Hasher for FxHasher {
    fn finish(&self) -> u64 {
        self.hash
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    fn write_usize(&mut self, value: usize) {
        self.add(value as u64);
    }
}

fn check_cancel(cancel: &CancelToken) -> Result<(), ScanError> {
    if cancel.is_cancelled() {
        Err(ScanError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod dispatch_tests {
    use std::path::PathBuf;

    use super::*;

    fn job(n: usize) -> Job {
        Job {
            dir_id: NodeId::ROOT,
            name: None,
            path: Some(PathBuf::from(format!("job-{n}"))),
            parent: None,
        }
    }

    #[test]
    fn full_queue_leaves_the_rest_waiting_without_blocking() {
        let (tx, rx) = mpsc::sync_channel::<Job>(2);
        let mut waiting: Vec<Job> = (0..5).map(job).collect();
        // Nothing receives here. A blocking send would hang this test, so returning at
        // all is part of the check. The stack pops from the back, so job-4 and job-3 go first.
        dispatch(&tx, &mut waiting).unwrap();
        assert_eq!(waiting.len(), 3, "two fit in the queue, three keep waiting");
        assert_eq!(
            waiting.last().unwrap().path.as_deref(),
            Some(Path::new("job-2"))
        );
        assert_eq!(
            rx.try_recv().unwrap().path.as_deref(),
            Some(Path::new("job-4"))
        );
        assert_eq!(
            rx.try_recv().unwrap().path.as_deref(),
            Some(Path::new("job-3"))
        );
    }

    #[test]
    fn dispatch_after_room_frees_sends_the_next_waiting_job_first() {
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let mut waiting: Vec<Job> = (0..3).map(job).collect();
        dispatch(&tx, &mut waiting).unwrap();
        assert_eq!(waiting.len(), 2);
        rx.try_recv().unwrap();
        dispatch(&tx, &mut waiting).unwrap();
        assert_eq!(
            rx.try_recv().unwrap().path.as_deref(),
            Some(Path::new("job-1"))
        );
        assert_eq!(waiting.len(), 1);
    }

    #[test]
    fn dispatch_reports_stopped_workers() {
        let (tx, rx) = mpsc::sync_channel::<Job>(2);
        drop(rx);
        let mut waiting: Vec<Job> = vec![job(0)];
        assert!(matches!(
            dispatch(&tx, &mut waiting),
            Err(ScanError::WorkersStopped)
        ));
    }
}
