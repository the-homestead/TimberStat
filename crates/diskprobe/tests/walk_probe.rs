//! Ignored probe: how fast can the Windows bulk listing walk a real drive with nothing else
//! attached (no tree, no hashing, no coordinator)? Run with:
//! `cargo test -p timberstat-diskprobe --release --test walk_probe -- --ignored --nocapture`

#![cfg(windows)]

use std::{
    ffi::OsString,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Instant,
};

use timberstat_diskprobe::dir_list::{
    DirHandle, ReadBuffer, open_child, open_root, read_dir_handle,
};

struct Queue {
    stack: Mutex<Vec<(Arc<DirHandle>, OsString)>>,
    done: AtomicBool,
}

/// Pops work from a shared stack. Kept for comparison runs (WALK_SHARED=1).
fn drain(queue: &Queue, buffer: &mut ReadBuffer, listed: &AtomicU64, entries: &AtomicU64) {
    let mut open_ns = 0u128;
    let mut read_ns = 0u128;
    let mut close_ns = 0u128;
    loop {
        let job = queue.stack.lock().unwrap().pop();
        let Some((parent, name)) = job else {
            if queue.done.load(Ordering::Relaxed) {
                println!(
                    "thread {}: open {} ms, read {} ms, close {} ms",
                    thread_id(),
                    open_ns / 1_000_000,
                    read_ns / 1_000_000,
                    close_ns / 1_000_000
                );
                return;
            }
            thread::sleep(std::time::Duration::from_millis(1));
            continue;
        };
        let t = Instant::now();
        let handle = open_child(&parent, &name);
        open_ns += t.elapsed().as_nanos();
        let Ok(handle) = handle else {
            continue;
        };
        let handle = Arc::new(handle);
        let mut found: Vec<OsString> = Vec::new();
        let t = Instant::now();
        let result = read_dir_handle(&handle, buffer, |entry| {
            entries.fetch_add(1, Ordering::Relaxed);
            if entry.is_dir() {
                found.push(entry.name);
            }
        });
        read_ns += t.elapsed().as_nanos();
        listed.fetch_add(1, Ordering::Relaxed);
        if result.is_err() {
            let t = Instant::now();
            drop(handle);
            close_ns += t.elapsed().as_nanos();
            continue;
        }
        let t = Instant::now();
        let mut stack = queue.stack.lock().unwrap();
        for child in found {
            stack.push((Arc::clone(&handle), child));
        }
        drop(stack);
        // Only the Arc in this function is left when there are no children.
        if Arc::strong_count(&handle) == 1 {
            drop(handle);
        }
        close_ns += t.elapsed().as_nanos();
    }
}

fn thread_id() -> u32 {
    // Cheap enough for a diagnostic print.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

/// Same walk, but takes a batch of jobs per lock and pushes children in one lock.
fn drain_batched(
    queue: &Queue,
    buffer: &mut ReadBuffer,
    listed: &AtomicU64,
    entries: &AtomicU64,
    batch: usize,
) {
    let mut pending: Vec<(Arc<DirHandle>, OsString)> = Vec::new();
    let mut children: Vec<(Arc<DirHandle>, OsString)> = Vec::new();
    loop {
        if pending.is_empty() {
            let mut stack = queue.stack.lock().unwrap();
            while pending.len() < batch {
                match stack.pop() {
                    Some(job) => pending.push(job),
                    None => break,
                }
            }
            drop(stack);
            if pending.is_empty() {
                if queue.done.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }
        }
        let mut work = std::mem::take(&mut pending);
        for (parent, name) in work.drain(..) {
            children.clear();
            let Ok(handle) = open_child(&parent, &name) else {
                continue;
            };
            let handle = Arc::new(handle);
            let result = read_dir_handle(&handle, buffer, |entry| {
                entries.fetch_add(1, Ordering::Relaxed);
                if entry.is_dir() {
                    children.push((Arc::clone(&handle), entry.name));
                }
            });
            listed.fetch_add(1, Ordering::Relaxed);
            if result.is_ok() {
                // Keep exploring what this folder found in the same batch.
                pending.append(&mut children);
                if pending.len() > batch {
                    let extra: Vec<_> = pending.split_off(batch);
                    queue.stack.lock().unwrap().extend(extra);
                }
            }
        }
    }
}

/// Walks one thread-private stack (no shared lock).
fn drain_local(
    stack: &mut Vec<(Arc<DirHandle>, OsString)>,
    buffer: &mut ReadBuffer,
    listed: &AtomicU64,
    entries: &AtomicU64,
) {
    while let Some((parent, name)) = stack.pop() {
        let Ok(handle) = open_child(&parent, &name) else {
            continue;
        };
        let handle = Arc::new(handle);
        let mut found: Vec<OsString> = Vec::new();
        let result = read_dir_handle(&handle, buffer, |entry| {
            entries.fetch_add(1, Ordering::Relaxed);
            if entry.is_dir() {
                found.push(entry.name);
            }
        });
        listed.fetch_add(1, Ordering::Relaxed);
        if result.is_err() {
            continue;
        }
        for child in found {
            stack.push((Arc::clone(&handle), child));
        }
    }
}

#[test]
#[ignore]
fn walk_c_drive_without_building_a_tree() {
    let threads: usize = std::env::var("WALK_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(32);
    let root_path = std::env::var("WALK_ROOT").unwrap_or_else(|_| "C:/".to_string());
    let shared = std::env::var_os("WALK_SHARED").is_some();
    let batch: usize = std::env::var("WALK_BATCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let started = Instant::now();
    let root = Arc::new(open_root(Path::new(&root_path)).unwrap());
    let mut initial: Vec<OsString> = Vec::new();
    let mut buffer = ReadBuffer::new();
    read_dir_handle(&root, &mut buffer, |entry| {
        if entry.is_dir() {
            initial.push(entry.name);
        }
    })
    .unwrap();
    let listed = Arc::new(AtomicU64::new(0));
    let entries = Arc::new(AtomicU64::new(0));
    let mut handles = Vec::new();
    if shared {
        let queue = Arc::new(Queue {
            stack: Mutex::new(
                initial
                    .into_iter()
                    .map(|n| (Arc::clone(&root), n))
                    .collect(),
            ),
            done: AtomicBool::new(false),
        });
        for _ in 0..threads {
            let queue = Arc::clone(&queue);
            let listed = Arc::clone(&listed);
            let entries = Arc::clone(&entries);
            handles.push(thread::spawn(move || {
                let mut buffer = ReadBuffer::new();
                if batch > 0 {
                    drain_batched(&queue, &mut buffer, &listed, &entries, batch);
                } else {
                    drain(&queue, &mut buffer, &listed, &entries);
                }
            }));
        }
        loop {
            thread::sleep(std::time::Duration::from_millis(200));
            let empty = queue.stack.lock().unwrap().is_empty();
            if empty {
                let active = listed.load(Ordering::Relaxed);
                thread::sleep(std::time::Duration::from_millis(300));
                if listed.load(Ordering::Relaxed) == active
                    && queue.stack.lock().unwrap().is_empty()
                {
                    queue.done.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
    } else {
        let mut seeds: Vec<Vec<(Arc<DirHandle>, OsString)>> = vec![Vec::new(); threads];
        for (index, name) in initial.into_iter().enumerate() {
            seeds[index % threads].push((Arc::clone(&root), name));
        }
        for mut stack in seeds {
            let listed = Arc::clone(&listed);
            let entries = Arc::clone(&entries);
            handles.push(thread::spawn(move || {
                let mut buffer = ReadBuffer::new();
                drain_local(&mut stack, &mut buffer, &listed, &entries);
            }));
        }
    }
    for h in handles {
        h.join().unwrap();
    }
    let elapsed = started.elapsed();
    println!(
        "walked {} folders, {} entries in {:.2?} with {} threads ({:.0} folders/s, shared={})",
        listed.load(Ordering::Relaxed),
        entries.load(Ordering::Relaxed),
        elapsed,
        threads,
        listed.load(Ordering::Relaxed) as f64 / elapsed.as_secs_f64(),
        shared
    );
}
