//! Search extras: the `hash:` term's background checksum job, saved searches and the
//! recent-search history.
//!
//! `hash:` cannot be answered from the scan: the files must be read. The job hashes only the
//! files that the rest of the query keeps, refuses when that is more than [`HASH_BUDGET`]
//! bytes, and hands the matching node ids back to the query. Until it reports, `hash:`
//! matches nothing and the search notes say so.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui_kit::*;
use timberstat_core::config::{self, SavedSearch, push_history};
use timberstat_filesystem::NodeId;
use timberstat_hashing::{Algorithm, Observer, hash_file};
use timberstat_search::{HashTerm, compile, hash_candidates, hash_terms};

use super::Shell;

/// The most bytes one `hash:` search reads. Narrow the query to search more data.
pub(super) const HASH_BUDGET: u64 = 32 * 1024 * 1024 * 1024;

#[derive(Default)]
pub struct HashSearch {
    /// Query text the result below answers.
    for_text: String,
    pub(super) matched: Option<Arc<HashSet<NodeId>>>,
    /// Shown under the search box while the job runs or when it refused.
    pub(super) note: Option<String>,
    stop: Arc<AtomicBool>,
    task: Option<Task<()>>,
}

struct Flag(Arc<AtomicBool>);

impl Observer for Flag {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The searches list beside the search box.
#[derive(Default)]
pub struct SearchesUi {
    pub(super) open: bool,
    pub(super) saved: Vec<SavedSearch>,
    pub(super) history: Vec<String>,
}

impl HashSearch {
    /// The digest matches for `text`, when the job for exactly that text has finished.
    pub(super) fn matches_for(&self, text: &str) -> Option<&HashSet<NodeId>> {
        (self.for_text == text.trim())
            .then_some(self.matched.as_deref())
            .flatten()
    }
}

/// The algorithm a `hash:` term asks for: its name, or its digest length (64 digits reads as
/// SHA-256; write `hash:blake3=...` for BLAKE3).
fn term_algorithm(term: &HashTerm) -> Option<Algorithm> {
    match &term.algorithm {
        Some(name) => name.parse().ok(),
        None => Algorithm::from_hex_len(term.hex.len()),
    }
}

impl Shell {
    /// Starts, keeps or drops the checksum job so it matches the query text on screen.
    pub(super) fn sync_hash_search(&mut self, cx: &mut Context<Self>) {
        let text = self.query.text().to_string();
        let terms = match compile(&text) {
            Ok(Some(expr)) => Some((hash_terms(&expr), expr)),
            _ => None,
        };
        let Some((terms, expr)) = terms.filter(|(terms, _)| !terms.is_empty()) else {
            if self.hash_search.task.is_some() || self.hash_search.note.is_some() {
                self.hash_search.stop.store(true, Ordering::Relaxed);
                self.hash_search = HashSearch::default();
            }
            return;
        };
        if self.hash_search.for_text == text {
            return;
        }
        self.hash_search.stop.store(true, Ordering::Relaxed);
        self.hash_search = HashSearch {
            for_text: text.clone(),
            ..HashSearch::default()
        };
        let (Some(tree), Some(root)) = (self.tree.clone(), self.scan_root.clone()) else {
            return;
        };
        if self.scan_io.imported {
            self.hash_search.note = Some(
                "hash: an imported scan is not on this disk, so its files cannot be read.".into(),
            );
            return;
        }
        let mut wanted: Vec<(Algorithm, String)> = Vec::new();
        for term in &terms {
            match term_algorithm(term) {
                Some(algorithm) if algorithm.hex_len() == term.hex.len() => {
                    wanted.push((algorithm, term.hex.clone()))
                }
                _ => {
                    self.hash_search.note = Some(format!(
                        "hash: '{}' does not fit a {}-digit digest.",
                        term.algorithm.clone().unwrap_or_default(),
                        term.hex.len()
                    ));
                    return;
                }
            }
        }
        let dups = self.dup.members().cloned();
        let stop = self.hash_search.stop.clone();
        let base = timberstat_fileops::tree_base(&root);
        self.hash_search.note = Some("hash: finding the files to read…".into());
        let job = cx.background_executor().spawn(async move {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            let candidates = hash_candidates(&tree, &expr, now, dups.as_ref());
            let bytes: u64 = candidates
                .iter()
                .filter_map(|id| tree.node(*id))
                .map(|node| node.logical_size())
                .sum();
            if bytes > HASH_BUDGET {
                return Err(format!(
                    "hash: the rest of the query keeps {} of files; narrow it (size:, ext:, path:) \
                     to at most {} before hash: reads them.",
                    crate::scan::format_bytes(bytes),
                    crate::scan::format_bytes(HASH_BUDGET)
                ));
            }
            let mut algorithms: Vec<Algorithm> = wanted.iter().map(|(a, _)| *a).collect();
            algorithms.dedup();
            let flag = Flag(stop);
            let mut matched = HashSet::new();
            let mut unreadable = 0_usize;
            for id in candidates {
                let Some(relative) = tree.path_of(id) else {
                    continue;
                };
                let path: PathBuf = base.join(relative);
                match hash_file(&path, &algorithms, &flag) {
                    Ok(Some((_, digests))) => {
                        let hit = digests.iter().any(|digest| {
                            wanted
                                .iter()
                                .any(|(a, hex)| *a == digest.algorithm && *hex == digest.hex)
                        });
                        if hit {
                            matched.insert(id);
                        }
                    }
                    Ok(None) => return Err(String::new()),
                    Err(_) => unreadable += 1,
                }
            }
            Ok((matched, unreadable))
        });
        let for_text = text;
        self.hash_search.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |shell, cx| {
                if shell.hash_search.for_text != for_text {
                    return;
                }
                shell.hash_search.task = None;
                match result {
                    Ok((matched, unreadable)) => {
                        shell.hash_search.note = (unreadable > 0).then(|| {
                            format!(
                                "hash: {unreadable} file(s) could not be read and were left out."
                            )
                        });
                        shell.hash_search.matched = Some(Arc::new(matched));
                    }
                    Err(message) if message.is_empty() => {}
                    Err(message) => shell.hash_search.note = Some(message),
                }
                shell.query = shell.requery(&for_text);
                shell.refresh_tree_state(cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn toggle_searches_menu(&mut self, cx: &mut Context<Self>) {
        self.searches.open = !self.searches.open;
        cx.notify();
    }

    /// Records the query on screen in the recent-search history (Enter in the search box).
    pub(super) fn remember_search(&mut self) {
        let text = self.query.text().to_string();
        let before = self.searches.history.clone();
        push_history(&mut self.searches.history, &text);
        if before != self.searches.history {
            self.store_searches();
        }
    }

    /// Saves the query on screen under its own text. A repeat is not saved twice.
    pub(super) fn save_current_search(&mut self, cx: &mut Context<Self>) {
        let query = self.query.text().trim().to_string();
        if query.is_empty() || self.searches.saved.iter().any(|s| s.query == query) {
            return;
        }
        self.searches.saved.push(SavedSearch {
            name: query.clone(),
            query,
        });
        self.store_searches();
        cx.notify();
    }

    pub(super) fn delete_saved_search(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.searches.saved.len() {
            self.searches.saved.remove(index);
            self.store_searches();
            cx.notify();
        }
    }

    pub(super) fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        self.searches.history.clear();
        self.store_searches();
        cx.notify();
    }

    /// Puts `query` in the search box, runs it and keeps it in the recent searches.
    pub(super) fn apply_search(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.searches.open = false;
        self.set_search(query, window, cx);
        self.remember_search();
    }

    /// Searches for `query`, so the charts dim everything else. When it is already the search,
    /// clears it instead. Clicks on a chart's rows are not kept in the recent searches.
    pub(super) fn toggle_highlight(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on = self.query.text().trim() != query;
        self.set_search(if on { query } else { "" }.to_string(), window, cx);
    }

    fn set_search(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_search(window, cx);
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |state, cx| state.set_value(query.clone(), window, cx));
        }
        self.query = self.requery(&query);
        self.refresh_tree_state(cx);
        self.sync_hash_search(cx);
        cx.notify();
    }

    fn store_searches(&self) {
        match config::default_config_path() {
            Ok(path) => {
                if let Err(error) = config::store_searches(
                    &path,
                    self.searches.saved.clone(),
                    self.searches.history.clone(),
                ) {
                    tracing::error!(%error, "searches changed but could not be saved");
                }
            }
            Err(error) => {
                tracing::error!(%error, "searches changed but no config path is available")
            }
        }
    }
}
