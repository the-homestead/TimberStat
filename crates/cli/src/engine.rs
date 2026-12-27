use std::path::{Path, PathBuf};

use timberstat_core::config::{self, AppConfig};
use timberstat_engine::{self as shared, EngineError, ScanKind, ScanModeChoice, fast::FastPaths};
use timberstat_filesystem::{FileTree, ScanProvenance};
use timberstat_scanner::{ScanOptions, ScanProgress, ScanReport};

use crate::{
    args::Filters,
    cancel::Cancellation,
    error::{CliError, CliResult, EXIT_PARTIAL, EXIT_SUCCESS},
};

/// Shortest gap between two progress lines on stderr.
const PROGRESS_LINE_GAP: std::time::Duration = std::time::Duration::from_millis(250);

pub struct Scanned {
    pub tree: FileTree,
    pub report: ScanReport,
    pub root: PathBuf,
}

impl Scanned {
    pub fn provenance(&self) -> &ScanProvenance {
        self.tree
            .provenance()
            .expect("engine::scan validates scan provenance")
    }

    pub fn is_partial(&self) -> bool {
        self.report.issue_count() > 0
            || self
                .tree
                .node(self.tree.root())
                .is_none_or(|root| !root.totals().complete)
    }

    pub fn exit_code(&self) -> u8 {
        if self.is_partial() {
            EXIT_PARTIAL
        } else {
            EXIT_SUCCESS
        }
    }
}

/// Scans `roots` the way the GUI would, through the shared engine. One root: the drive's saved
/// mode decides between the file table and a folder walk. Several roots: one walk, merged under
/// a single tree. The saved exclusions apply, plus any given on the command line.
pub fn scan(roots: &[PathBuf], filters: &Filters, cancel: &Cancellation) -> CliResult<Scanned> {
    cancel.check()?;
    let root = roots
        .first()
        .ok_or_else(|| CliError::usage("missing input path"))?;
    let settings = load_settings();
    let options = options_for(&settings, filters);
    // Progress runs on the scan's coordinator thread; writing a line for every update slows
    // the walk itself, so at most one line goes out per PROGRESS_LINE_GAP.
    let mut last_line: Option<std::time::Instant> = None;
    let mut on_progress = |progress: ScanProgress| {
        if last_line.is_some_and(|at| at.elapsed() < PROGRESS_LINE_GAP) {
            return;
        }
        last_line = Some(std::time::Instant::now());
        eprintln!(
            "scan: {} entries, {} directories",
            progress.entries_visited, progress.directories_read
        );
    };
    let scan_started = std::time::Instant::now();
    let output = if roots.len() > 1 {
        eprintln!(
            "scan: scanning {} folders as one tree (folder walk)",
            roots.len()
        );
        shared::scan_walk_roots(roots, &options, cancel.scan_token(), &mut on_progress)
    } else {
        let kind = shared::plan(root, drive_choice(&settings, root), None);
        eprintln!("scan: scanning {} ({})", root.display(), kind.label());
        match kind {
            ScanKind::Walk => {
                shared::scan_walk(root, &options, cancel.scan_token(), &mut on_progress)
            }
            ScanKind::Fast => shared::scan_mft_or_walk(
                root,
                &FastPaths::for_this_run(),
                &options,
                cancel.scan_token(),
                &mut on_progress,
            ),
        }
    }
    .map_err(|error| match error {
        EngineError::Cancelled => CliError::cancelled(),
        EngineError::Failed(message) => CliError::failure(message),
    })?;
    eprintln!(
        "{}",
        timberstat_core::timing::line("scan", scan_started.elapsed())
    );
    if let Some(reason) = &output.report.fallback_reason {
        eprintln!("scan: {reason}; folder walk used instead");
    }
    cancel.check()?;
    if output.tree.provenance().is_none() {
        return Err(CliError::failure("scan completed without provenance"));
    }
    let scanned = Scanned {
        tree: output.tree,
        report: output.report,
        root: root.clone(),
    };
    eprintln!(
        "scan: visited {} entries; {} issues",
        scanned.report.entries_visited,
        scanned.report.issue_count()
    );
    report_issues(&scanned);
    Ok(scanned)
}

/// The user's saved settings. Unreadable settings fall back to the defaults, with a note.
fn load_settings() -> AppConfig {
    match config::default_config_path().and_then(|path| config::load_from(&path)) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("scan: settings unreadable, using defaults: {error}");
            AppConfig::default()
        }
    }
}

/// The engine's options from the saved settings, with the command line's exclusions added.
fn options_for(settings: &AppConfig, filters: &Filters) -> ScanOptions {
    let mut options = shared::options::scan_options(
        &settings.exclude_extensions,
        &settings.exclude_paths,
        &settings.exclude_folder_names,
        settings.scan_threads as usize,
        settings.scan_skip_hidden,
        settings.scan_track_hardlinks,
        settings.scan_skip_common_folders,
    );
    options.exclude.extend(filters.exclude.iter().cloned());
    options
        .exclude_extensions
        .extend(shared::options::normalize_extensions(
            &filters.exclude_extensions,
        ));
    options.exclude_extensions = shared::options::normalize_extensions(&options.exclude_extensions);
    if !options.exclude.is_empty() || !options.exclude_extensions.is_empty() {
        eprintln!(
            "scan: leaving out {} folder(s) and {} file type(s)",
            options.exclude.len(),
            options.exclude_extensions.len()
        );
    }
    options
}

/// The mode the user saved for this drive. Paths without a drive letter use Auto.
fn drive_choice(settings: &AppConfig, root: &Path) -> ScanModeChoice {
    shared::drive_letter(root).map_or(ScanModeChoice::Auto, |letter| {
        shared::choice_for(&settings.drive_modes, letter)
    })
}

fn report_issues(scanned: &Scanned) {
    if !scanned.is_partial() {
        return;
    }
    eprintln!("scan: result is partial; exit code will be {EXIT_PARTIAL}");
    for issue in scanned.report.issues.iter().take(5) {
        eprintln!("scan: issue {}: {}", issue.path.display(), issue.message);
    }
}
